// land-check.sh's reruns of failed test steps, with fake test binaries and a fake vitest.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fixtureRoot } from "./gate-helpers.mjs";
import { failedFiles, rerunVerdict } from "./land-vitest.mjs";

const SKIP = process.platform === "win32" && "bash runner";
const here = (f) => readFileSync(new URL(`./${f}`, import.meta.url), "utf8");

/** A throwaway repository holding land-check.sh and the two rerun helpers, and a target dir. */
function setup() {
  const root = fixtureRoot({
    "scripts/land-check.sh": here("land-check.sh"),
    "scripts/land-rust-tests.mjs": here("land-rust-tests.mjs"),
    "scripts/land-vitest.mjs": here("land-vitest.mjs"),
    "crates/fin-a/Cargo.toml": "[package]\nname = \"fin-a\"\n",
    "crates/fin-a/tests/t.rs": "",
  });
  const git = (...a) => spawnSync("git", ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", ...a], { cwd: root, encoding: "utf8" });
  git("init", "-q");
  git("add", "-A");
  git("commit", "-q", "-m", "x");
  return { root, target: fixtureRoot({}), log: join(fixtureRoot({}), "calls.log") };
}

/** A fake test binary: fails its first `fails` runs, then passes; logs each run with a timestamp. */
function binary(dir, name, fails, log) {
  const exe = join(dir, name);
  const count = join(dir, `${name}.count`);
  writeFileSync(exe, `#!/bin/sh\nn=$(cat ${count} 2>/dev/null || echo 0); n=$((n + 1)); echo $n > ${count}\necho "${name} $n $(date +%s%N)" >> ${log}\n[ $n -gt ${fails} ]\n`);
  chmodSync(exe, 0o755);
  return exe;
}

function testsList(root, target, exes) {
  const tests = exes.map(([target_, exe]) => ({ crate: "fin-a", version: "0.0.0", manifest: join(root, "crates/fin-a/Cargo.toml"), target: target_, kind: ["test"], src: join(root, `crates/fin-a/tests/${target_}.rs`), exe }));
  writeFileSync(join(target, "land-tests.json"), JSON.stringify({ tests, linked: [] }));
}

function check({ root, target }, steps, env = {}) {
  const file = join(fixtureRoot({ "steps.tsv": `${steps.map((s) => s.join("\t")).join("\n")}\n` }), "steps.tsv");
  return spawnSync("bash", ["-e", "-o", "pipefail", "scripts/land-check.sh"], {
    cwd: root, encoding: "utf8",
    env: { ...process.env, LAND_BASE: "HEAD", LAND_HEAD: "HEAD", LAND_CHECK_STEPS: file, LAND_CHECK_SKIP_SETUP: "1", LAND_CARGO_TARGET_DIR: target, CARGO_TARGET_DIR: target, ...env },
  });
}

const RUST = ["rust tests", "tests", "node scripts/land-rust-tests.mjs run fin-a", "node scripts/land-rust-tests.mjs rerun"];
const summary = (r) => r.stdout.slice(r.stdout.indexOf("land-check summary"));

test("a Rust test binary that fails beside the group and passes alone: the check passes and names it", { skip: SKIP }, () => {
  const s = setup();
  testsList(s.root, s.target, [["t", binary(s.target, "flaky", 1, s.log)], ["u", binary(s.target, "steady", 0, s.log)]]);
  const r = check(s, [RUST, ["other", "tests", `sleep 1; echo "other-end $(date +%s%N)" >> ${s.log}`]]);
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.match(summary(r), /rust tests +ok \(1 failed then passed on rerun: fin-a crates\/fin-a\/tests\/t\.rs\)/);
  assert.match(r.stdout, /\nFLAKY: fin-a crates\/fin-a\/tests\/t\.rs\n/);
  assert.match(r.stdout, /land-check: passed in .*\nland-check: flaky: .*\n {2}FLAKY: fin-a crates\/fin-a\/tests\/t\.rs\n$/, "the very end lists the flakes");
  // Only the failed binary ran again, once, after the whole group had ended.
  const calls = readFileSync(s.log, "utf8").trim().split("\n").map((l) => l.split(" "));
  assert.deepEqual(calls.filter((c) => c[0] !== "other-end").map((c) => `${c[0]} ${c[1]}`).sort(), ["flaky 1", "flaky 2", "steady 1"]);
  const end = BigInt(calls.find((c) => c[0] === "other-end")[1]);
  assert.ok(BigInt(calls.find((c) => c[0] === "flaky" && c[1] === "2")[2]) > end, "the rerun came after the group");
});

test("a Rust test binary that fails twice fails the check, naming it", { skip: SKIP }, () => {
  const s = setup();
  testsList(s.root, s.target, [["t", binary(s.target, "broken", 5, s.log)]]);
  const r = check(s, [RUST]);
  assert.equal(r.status, 1);
  assert.match(r.stdout, /land-rust-tests: FAILED again fin-a crates\/fin-a\/tests\/t\.rs/);
  assert.match(summary(r), /rust tests +FAILED \(exit 1\), and again on its rerun/);
  assert.doesNotMatch(r.stdout, /FLAKY/);
});

test("LAND_CHECK_NO_RERUN=1: a failed binary runs once and fails the check", { skip: SKIP }, () => {
  const s = setup();
  testsList(s.root, s.target, [["t", binary(s.target, "flaky", 1, s.log)]]);
  const r = check(s, [RUST], { LAND_CHECK_NO_RERUN: "1" });
  assert.equal(r.status, 1);
  assert.equal(readFileSync(s.log, "utf8").trim().split("\n").length, 1);
  assert.match(summary(r), /rust tests +FAILED \(exit 1\) after/);
});

test("only test steps rerun: a failed gate fails at once", { skip: SKIP }, () => {
  const s = setup();
  const r = check(s, [["gates", "-", `echo gate >> ${s.log}; exit 1`]]);
  assert.equal(r.status, 1);
  assert.equal(readFileSync(s.log, "utf8").trim(), "gate");
  assert.doesNotMatch(r.stdout, /rerun/);
});

/** A vitest JSON report: [file, [test, status]…]… */
const report = (root, files) => JSON.stringify({
  testResults: files.map(([f, tests]) => ({ name: join(root, f), status: tests.some(([, st]) => st === "failed") ? "failed" : "passed", assertionResults: tests.map(([t, st]) => ({ fullName: t, status: st })) })),
});

/** The check's vitest step (writes the report, fails) and a fake `vitest` for its rerun. */
function vitest(s, rerunFails) {
  const first = report(s.root, [["apps/finisherd/test/projects.test.ts", [["a bind during a client's long call", "failed"], ["other", "passed"]]], ["apps/finisherd/test/ok.test.ts", [["fine", "passed"]]]]);
  writeFileSync(join(s.target, "first.json"), first);
  const again = report(s.root, [["apps/finisherd/test/projects.test.ts", [["a bind during a client's long call", rerunFails ? "failed" : "passed"], ["other", "passed"]]]]);
  writeFileSync(join(s.target, "again.json"), again);
  const fake = join(s.target, "vitest");
  writeFileSync(fake, `#!/bin/sh\necho "vitest $*" >> ${s.log}\nfor a; do case "$a" in --outputFile.json=*) cp ${join(s.target, "again.json")} "\${a#--outputFile.json=}";; esac; done\nexit ${rerunFails ? 1 : 0}\n`);
  chmodSync(fake, 0o755);
  return [["vitest", "tests", `cp ${join(s.target, "first.json")} "$LAND_VITEST_JSON"; exit 1`, 'node scripts/land-vitest.mjs rerun "$LAND_VITEST_JSON"'], { LAND_VITEST_CMD: fake }];
}

test("a vitest file that fails beside the group and passes alone: the check passes and names the test", { skip: SKIP }, () => {
  const s = setup();
  const [step, env] = vitest(s, false);
  const r = check(s, [step], env);
  assert.equal(r.status, 0, r.stdout + r.stderr);
  // Only the failed file ran again.
  assert.match(readFileSync(s.log, "utf8"), /^vitest run --passWithNoTests --reporter=default --reporter=json --outputFile\.json=\S+ apps\/finisherd\/test\/projects\.test\.ts\n$/);
  assert.match(summary(r), /vitest +ok \(1 failed then passed on rerun: apps\/finisherd\/test\/projects\.test\.ts > a bind during a client's long call\)/);
  assert.match(r.stdout, /\nFLAKY: apps\/finisherd\/test\/projects\.test\.ts\n.*\n {2}- a bind during a client's long call/);
  assert.match(r.stdout, /FLAKY: apps\/finisherd\/test\/projects\.test\.ts > a bind during a client's long call\n$/);
});

test("a vitest file that fails twice fails the check, naming it; no report means no rerun", { skip: SKIP }, () => {
  const s = setup();
  const [step, env] = vitest(s, true);
  const r = check(s, [step], env);
  assert.equal(r.status, 1);
  assert.match(r.stdout, /land-vitest: FAILED again apps\/finisherd\/test\/projects\.test\.ts \(a bind during a client's long call\)/);
  assert.match(summary(r), /vitest +FAILED \(exit 1\), and again on its rerun/);
  const t = setup();
  const n = check(t, [["vitest", "tests", "exit 1", 'node scripts/land-vitest.mjs rerun "$LAND_VITEST_JSON"']]);
  assert.equal(n.status, 1);
  assert.match(n.stdout, /no report at .*: nothing to rerun/);
});

test("land-vitest's pure parts: failed files with their tests; a file the rerun did not run is no pass", () => {
  const r = JSON.parse(report("/r", [["a.test.ts", [["x", "failed"]]], ["b.test.ts", [["y", "passed"]]]]));
  assert.deepEqual(failedFiles(r, "/r"), [{ file: "a.test.ts", tests: ["x"] }]);
  const first = [{ file: "a.test.ts", tests: ["x"] }];
  const cwd = process.cwd();
  assert.deepEqual(rerunVerdict(first, { testResults: [{ name: join(cwd, "a.test.ts"), status: "passed" }] }), { flaky: first, failed: [] });
  assert.deepEqual(rerunVerdict(first, { testResults: [] }), { flaky: [], failed: first });
  assert.deepEqual(rerunVerdict(first, null), { flaky: [], failed: first });
});

test("the plan gives the two test steps their reruns, and only them", async () => {
  const { plan } = await import("./land-plan.mjs");
  const crate = (name) => ({ name, dir: `crates/${name}`, deps: [], registryDeps: [], isDefault: true });
  const p = plan({ changed: ["Cargo.lock", "package.json"], crates: [crate("fin"), crate("fin-core")], packages: [{ name: "finisherd", dir: "apps/finisherd", deps: [] }] });
  const withRerun = p.steps.filter((x) => x.rerun).map((x) => [x.name, x.rerun]);
  assert.deepEqual(withRerun.map(([n]) => n), ["rust tests", "vitest"]);
  assert.match(withRerun[0][1], /node scripts\/land-rust-tests\.mjs rerun$/);
  assert.match(withRerun[1][1], /node scripts\/land-vitest\.mjs rerun "\$LAND_VITEST_JSON"$/);
  assert.match(p.steps.find((x) => x.name === "vitest").run, /--reporter=default --reporter=json --outputFile\.json="\$LAND_VITEST_JSON"/);
});

// land-check.sh's reruns of failed test steps, with fake test binaries and a fake vitest.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { chmodSync, existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fixtureRoot } from "./gate-helpers.mjs";
import { failedFiles, rerunVerdict, unpinned } from "./land-vitest.mjs";
import { fileURLToPath } from "node:url";

// The runner exports its LAND_* settings (land.env) into the check, and so into these tests: drop them, so a
// setting such as LAND_CHECK_SERIAL=1 on the queue host cannot change what a test asserts.
const baseEnv = Object.fromEntries(Object.entries(process.env).filter(([k]) => !k.startsWith("LAND_")));

const SKIP = process.platform === "win32" && "bash runner";
const here = (f) => readFileSync(new URL(`./${f}`, import.meta.url), "utf8");

/** A throwaway repository holding land-check.sh and the two rerun helpers, and a target dir. */
function setup() {
  const root = fixtureRoot({
    "scripts/land-check.sh": here("land-check.sh"),
    "scripts/land-target-root.sh": here("land-target-root.sh"),
    "scripts/land-rust-tests.mjs": here("land-rust-tests.mjs"),
    "scripts/land-vitest.mjs": here("land-vitest.mjs"),
    "scripts/land-nextest.mjs": here("land-nextest.mjs"),
    "scripts/land-blame.mjs": here("land-blame.mjs"),
    "scripts/land-plan.mjs": here("land-plan.mjs"),
    "scripts/land-refs.mjs": here("land-refs.mjs"),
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

// LAND_TEST_BASH: the bash to run the check with, e.g. macOS's /bin/bash 3.2 (an empty array is unbound under set -u there).
const CHECK_BASH = process.env.LAND_TEST_BASH || "bash";

function check({ root, target }, steps, env = {}) {
  const file = join(fixtureRoot({ "steps.tsv": `${steps.map((s) => s.join("\t")).join("\n")}\n` }), "steps.tsv");
  return spawnSync(CHECK_BASH, ["-e", "-o", "pipefail", "scripts/land-check.sh"], {
    cwd: root, encoding: "utf8",
    env: { ...baseEnv, LAND_BASE: "HEAD", LAND_HEAD: "HEAD", LAND_CHECK_STEPS: file, LAND_CHECK_SKIP_SETUP: "1", LAND_CARGO_TARGET_DIR: target, CARGO_TARGET_DIR: target, LAND_RUST_RUNNER: "cargo", ...env },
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
const A = "apps/finisherd/test/projects.test.ts";
const B = "apps/finisherd/test/other.test.ts";
const BIND = "a bind during a client's long call";

/**
 * A fake `vitest`: its n-th call writes `calls[n].report` as the JSON report, prints
 * `calls[n].output` and exits `calls[n].exit`. Returns the check's vitest step and its env.
 */
function fakeVitest(s, calls) {
  const dir = fixtureRoot({});
  calls.forEach((c, i) => {
    writeFileSync(join(dir, `report-${i + 1}.json`), report(s.root, c.report));
    writeFileSync(join(dir, `out-${i + 1}.txt`), c.output ?? " Test Files  1 failed\n");
  });
  const fake = join(dir, "vitest");
  const exits = calls.map((c, i) => `${i + 1}) exit ${c.exit} ;;`).join(" ");
  writeFileSync(fake, `#!/bin/sh
n=$(cat ${dir}/count 2>/dev/null || echo 0); n=$((n + 1)); echo $n > ${dir}/count
echo "vitest $*" >> ${s.log}
for a; do case "$a" in --outputFile.json=*) cp ${dir}/report-$n.json "\${a#--outputFile.json=}";; esac; done
cat ${dir}/out-$n.txt
case $n in ${exits} esac
`);
  chmodSync(fake, 0o755);
  const step = ["vitest", "tests", 'node scripts/land-vitest.mjs run "$LAND_VITEST_JSON" --passWithNoTests', 'node scripts/land-vitest.mjs rerun "$LAND_VITEST_JSON"'];
  return [step, { LAND_VITEST_CMD: fake }];
}
const calls = (s) => readFileSync(s.log, "utf8").trim().split("\n");
const failedA = { report: [[A, [[BIND, "failed"], ["other", "passed"]]], [B, [["fine", "passed"]]]], exit: 1 };

test("a vitest file that fails beside the group and passes alone: the check passes and names the test", { skip: SKIP }, () => {
  const s = setup();
  const [step, env] = fakeVitest(s, [failedA, { report: [[A, [[BIND, "passed"], ["other", "passed"]]]], exit: 0 }]);
  const r = check(s, [step], env);
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.match(calls(s)[1], new RegExp(`^vitest run --reporter=default --reporter=json --outputFile\\.json=\\S+ --passWithNoTests ${A}$`), "only the failed file ran again");
  assert.match(summary(r), new RegExp(`vitest +ok \\(1 failed then passed on rerun: ${A} > ${BIND}\\)`));
  assert.match(r.stdout, new RegExp(`\\nFLAKY: ${A}\\n.*\\n {2}- ${BIND}`));
  assert.match(r.stdout, new RegExp(`FLAKY: ${A} > ${BIND}\\n$`));
});

test("a vitest file that fails twice fails the check, naming it", { skip: SKIP }, () => {
  const s = setup();
  const [step, env] = fakeVitest(s, [failedA, failedA]);
  const r = check(s, [step], env);
  assert.equal(r.status, 1);
  assert.match(r.stdout, new RegExp(`land-vitest: FAILED again ${A} \\(${BIND}\\)`));
  assert.match(summary(r), /vitest +FAILED \(exit 1\), and again on its rerun/);
});

test("a rerun whose files all pass but which exits non-zero (an unhandled error) does not pass", { skip: SKIP }, () => {
  const s = setup();
  const [step, env] = fakeVitest(s, [failedA, { report: [[A, [[BIND, "passed"]]]], exit: 1, output: "⎯⎯⎯⎯ Unhandled Rejection ⎯⎯⎯⎯\n      Errors  1 error\n" }]);
  const r = check(s, [step], env);
  assert.equal(r.status, 1, r.stdout);
  assert.match(r.stdout, /land-vitest: the rerun exited 1 with an error outside any test file: it does not pass/);
  assert.match(summary(r), /vitest +FAILED \(exit 1\), and again on its rerun/);
});

test("a first run with an error outside any test file is not rerun, even when a file also failed", { skip: SKIP }, () => {
  for (const marker of ["⎯⎯⎯⎯⎯⎯ Unhandled Errors ⎯⎯⎯⎯⎯⎯", "      Errors  1 error", "Caused by: Error: Worker exited unexpectedly with signal SIGKILL", "⎯⎯⎯⎯⎯ Uncaught Exception ⎯⎯⎯⎯⎯"]) {
    const s = setup();
    const [step, env] = fakeVitest(s, [{ ...failedA, output: ` FAIL  ${A}\n${marker}\n` }, { report: [[A, [[BIND, "passed"]]]], exit: 0 }]);
    const r = check(s, [step], env);
    assert.equal(r.status, 1, marker);
    assert.equal(calls(s).length, 1, `${marker}: no rerun`);
    assert.match(r.stdout, /reported an error outside any test file .*: a rerun of the failed files would not see it, so no rerun/, marker);
  }
});

test("some files pass on the rerun, one fails again: the check fails and the end still names the flaky ones", { skip: SKIP }, () => {
  const s = setup();
  const both = { report: [[A, [[BIND, "failed"]]], [B, [["slow", "failed"]]]], exit: 1 };
  const [step, env] = fakeVitest(s, [both, { report: [[A, [[BIND, "passed"]]], [B, [["slow", "failed"]]]], exit: 1 }]);
  const r = check(s, [step], env);
  assert.equal(r.status, 1);
  assert.match(r.stdout, new RegExp(`land-vitest: FAILED again ${B} \\(slow\\)`));
  assert.match(r.stdout, new RegExp(`land-check: FAILED \\(exit 1\\).*\\nland-check: failed tests:\\n {2}FAILED: ${B} > slow\\nland-check: flaky: .*\\n {2}FLAKY: ${A} > ${BIND}\\n$`));
});

test("no vitest report means no rerun", { skip: SKIP }, () => {
  const t = setup();
  const n = check(t, [["vitest", "tests", "exit 1", 'node scripts/land-vitest.mjs rerun "$LAND_VITEST_JSON"']]);
  assert.equal(n.status, 1);
  assert.match(n.stdout, /no report at .*: nothing to rerun/);
});

test("an earlier landing's list of failed binaries is never rerun (a run that dies early writes none)", { skip: SKIP }, () => {
  const s = setup();
  const exe = binary(s.target, "old", 0, s.log);
  writeFileSync(join(s.target, "land-tests-failed.json"), JSON.stringify({ tests: [{ crate: "fin-a", manifest: join(s.root, "crates/fin-a/Cargo.toml"), target: "t", src: join(s.root, "crates/fin-a/tests/t.rs"), exe }], linked: [] }));
  const r = check(s, [["rust tests", "tests", "exit 1", "node scripts/land-rust-tests.mjs rerun"]]);
  assert.equal(r.status, 1);
  assert.match(r.stdout, /no land-tests-failed\.json .*: nothing to rerun/);
  assert.throws(() => readFileSync(s.log, "utf8"), /ENOENT/, "the old binary never ran");
});

test("the final lines name at most 10 flakes, then point at the log", { skip: SKIP }, () => {
  const s = setup();
  testsList(s.root, s.target, Array.from({ length: 12 }, (_, i) => [`t${i}`, binary(s.target, `f${i}`, 1, s.log)]));
  const r = check(s, [RUST]);
  assert.equal(r.status, 0, r.stdout + r.stderr);
  const tail = r.stdout.slice(r.stdout.indexOf("land-check: flaky:"));
  assert.equal((tail.match(/ {2}FLAKY: /g) ?? []).length, 10);
  assert.match(tail, / {2}… and 2 more: see the FLAKY blocks in the log\n$/);
  assert.match(summary(r), /rust tests +ok \(12 failed then passed on rerun: /);
});

test("land-vitest's pure parts: failed files, unpinned-error markers, the rerun's verdict", () => {
  const r = JSON.parse(report("/r", [["a.test.ts", [["x", "failed"]]], ["b.test.ts", [["y", "passed"]]]]));
  assert.deepEqual(failedFiles(r, "/r"), [{ file: "a.test.ts", tests: ["x"] }]);
  assert.equal(unpinned("\u001b[31m⎯⎯⎯⎯⎯⎯ Unhandled Errors ⎯⎯⎯⎯⎯⎯\u001b[39m\n"), "⎯⎯⎯⎯⎯⎯ Unhandled Errors ⎯⎯⎯⎯⎯⎯");
  assert.equal(unpinned(" Test Files  1 failed | 3 passed\n      Tests  1 failed\n"), null);
  const first = [{ file: "a.test.ts", tests: ["x"] }];
  const cwd = process.cwd();
  const passed = { testResults: [{ name: join(cwd, "a.test.ts"), status: "passed" }] };
  assert.deepEqual(rerunVerdict(first, passed, 0), { flaky: first, failed: [], exitFailed: false });
  assert.deepEqual(rerunVerdict(first, passed, 1), { flaky: first, failed: [], exitFailed: true });
  assert.deepEqual(rerunVerdict(first, { testResults: [] }, 0), { flaky: [], failed: first, exitFailed: false });
  assert.deepEqual(rerunVerdict(first, null, 1), { flaky: [], failed: first, exitFailed: true });
});

test("the plan gives the two test steps their reruns, and only them", async () => {
  const { plan } = await import("./land-plan.mjs");
  const crate = (name) => ({ name, dir: `crates/${name}`, deps: [], registryDeps: [], isDefault: true });
  const p = plan({ changed: ["Cargo.lock", "package.json"], crates: [crate("fin"), crate("fin-core")], packages: [{ name: "finisherd", dir: "apps/finisherd", deps: [] }] });
  const withRerun = p.steps.filter((x) => x.rerun).map((x) => [x.name, x.rerun]);
  assert.deepEqual(withRerun.map(([n]) => n), ["rust tests", "vitest"]);
  assert.match(withRerun[0][1], /node scripts\/land-rust-tests\.mjs rerun$/);
  assert.match(withRerun[1][1], /node scripts\/land-vitest\.mjs rerun "\$LAND_VITEST_JSON"$/);
  assert.match(p.steps.find((x) => x.name === "vitest").run, /node scripts\/land-vitest\.mjs run "\$LAND_VITEST_JSON" --passWithNoTests/);
});

test("the end of a rejection names every failed test: Rust (binary + name) and vitest (file > name)", { skip: SKIP }, () => {
  const s = setup();
  testsList(s.root, s.target, [["t", binary(s.target, "broken", 5, s.log)], ["u", binary(s.target, "fine", 0, s.log)]]);
  const [step, env] = fakeVitest(s, [failedA, failedA]);
  const r = check(s, [RUST, step], env);
  assert.equal(r.status, 1);
  assert.match(r.stdout, new RegExp(`land-check: FAILED \\(exit 1\\) after .*\\nland-check: failed tests:\\n {2}FAILED: fin-a crates/fin-a/tests/t\\.rs \\(exit 1\\)\\n {2}FAILED: ${A} > ${BIND}\\n$`));
  // Without a rerun the first run's failures are named.
  const t = setup();
  testsList(t.root, t.target, [["t", binary(t.target, "broken", 5, t.log)]]);
  const q = check(t, [RUST], { LAND_CHECK_NO_RERUN: "1" });
  assert.match(q.stdout, /land-check: failed tests:\n {2}FAILED: fin-a crates\/fin-a\/tests\/t\.rs\n$/);
});

test("the closing blocks are capped (20 failed, 10 flaky) so the summary and both fit the mailed 60 lines", { skip: SKIP }, () => {
  const s = setup();
  testsList(s.root, s.target, [
    ...Array.from({ length: 25 }, (_, i) => [`b${i}`, binary(s.target, `bad${i}`, 5, s.log)]),
    ...Array.from({ length: 12 }, (_, i) => [`f${i}`, binary(s.target, `flaky${i}`, 1, s.log)]),
  ]);
  const r = check(s, [RUST]);
  assert.equal(r.status, 1);
  const tail = r.stdout.trimEnd().split("\n");
  const from = tail.findIndex((l) => l.startsWith("land-check summary"));
  assert.ok(tail.length - from <= 60, `${tail.length - from} lines from the summary on`);
  const end = tail.slice(from).join("\n");
  assert.equal((end.match(/ {2}FAILED: /g) ?? []).length, 20);
  assert.match(end, / {2}… and 5 more: see the log\n/);
  assert.equal((end.match(/ {2}FLAKY: /g) ?? []).length, 10);
  assert.match(end, / {2}… and 2 more: see the FLAKY blocks in the log$/);
});

test("with a real-sized summary (about 25 steps) the caps shrink so the mailed 60 lines still start at the summary", { skip: SKIP }, () => {
  const s = setup();
  testsList(s.root, s.target, [
    ...Array.from({ length: 25 }, (_, i) => [`b${i}`, binary(s.target, `bad${i}`, 5, s.log)]),
    ...Array.from({ length: 12 }, (_, i) => [`f${i}`, binary(s.target, `flaky${i}`, 1, s.log)]),
  ]);
  const steps = [...Array.from({ length: 25 }, (_, i) => [`step ${i}`, "-", "true"]), RUST];
  const r = check(s, steps);
  assert.equal(r.status, 1);
  const mailed = r.stdout.trimEnd().split("\n").slice(-60).join("\n");
  assert.match(mailed, /^land-check summary /m, "the summary header is in the mailed tail");
  assert.match(mailed, /rust tests +FAILED/);
  const failed = (mailed.match(/ {2}FAILED: /g) ?? []).length;
  assert.ok(failed >= 1 && failed < 20, `${failed} failed named`);
  assert.match(mailed, new RegExp(` {2}… and ${25 - failed} more: see the log\\n`));
  assert.equal((mailed.match(/ {2}FLAKY: /g) ?? []).length, 10);
});

/** A PATH holding only `tools` (links to the real git, fakes for the rest): no cargo, node… unless named. */
function onlyTools(tools) {
  const dir = fixtureRoot({});
  for (const t of tools) {
    if (t === "git") spawnSync("ln", ["-s", spawnSync("sh", ["-c", "command -v git"], { encoding: "utf8" }).stdout.trim(), join(dir, "git")]);
    else {
      writeFileSync(join(dir, t), "#!/bin/sh\nexit 0\n");
      chmodSync(join(dir, t), 0o755);
    }
  }
  return dir;
}
// At load, so it must not throw where there is no `sh` (Windows, whose tests skip: SKIP).
const BASH = spawnSync("sh", ["-c", "command -v bash"], { encoding: "utf8" }).stdout?.trim() ?? "bash";
const broken = (path, env = {}) => {
  const s = setup();
  return spawnSync(BASH, ["-e", "-o", "pipefail", "scripts/land-check.sh"], { cwd: s.root, encoding: "utf8", env: { HOME: process.env.HOME, PATH: path, LAND_BASE: "HEAD", LAND_HEAD: "HEAD", ...env } });
};
const MACHINE = (t) => new RegExp(`^land-check: ${t} not found on PATH \\(.*\\): the queue machine's environment is broken, not this branch$`, "m");

test("a tool missing from PATH fails at once, exit 75, before any step, blaming the machine, not the branch", { skip: SKIP }, () => {
  const r = broken(onlyTools(["git"]));
  assert.equal(r.status, 75, r.stdout + r.stderr);
  for (const t of ["node", "cargo", "rustc", "pnpm", "cargo-deny"]) assert.match(r.stderr, MACHINE(t), t);
  assert.doesNotMatch(r.stdout, /===/, "no step ran");
  // The plan alone needs node and cargo only.
  const p = broken(onlyTools(["git", "node"]), { LAND_CHECK_PLAN: "1" });
  assert.equal(p.status, 75);
  assert.match(p.stderr, MACHINE("cargo"));
  assert.doesNotMatch(p.stderr, /pnpm not found/);
});

test("cargo-deny is not needed with FIN_SKIP_DENY=1; cargo-nextest only with LAND_RUST_RUNNER=nextest", { skip: SKIP }, () => {
  const base = ["git", "node", "cargo", "rustc", "pnpm"];
  const steps = join(fixtureRoot({ "s.tsv": "x\t-\ttrue\t-\n" }), "s.tsv");
  const env = { LAND_CHECK_STEPS: steps, LAND_CHECK_PREFLIGHT: "1", LAND_CHECK_SKIP_SETUP: "1" };
  const skip = broken(onlyTools(base), { ...env, FIN_SKIP_DENY: "1" });
  assert.doesNotMatch(skip.stderr, /not found on PATH/, skip.stderr);
  const deny = broken(onlyTools(base), env);
  assert.equal(deny.status, 75);
  assert.match(deny.stderr, MACHINE("cargo-deny"));
  const nx = broken(onlyTools([...base, "cargo-deny"]), { ...env, LAND_RUST_RUNNER: "nextest" });
  assert.equal(nx.status, 75);
  assert.match(nx.stderr, MACHINE("cargo-nextest"));
  const auto = broken(onlyTools([...base, "cargo-deny"]), env);
  assert.doesNotMatch(auto.stderr, /cargo-nextest not found/, "without the demand a missing nextest falls back");
});

test("too little free disk fails the disk step first with exit 75, naming the machine, not the branch", { skip: SKIP }, () => {
  const s = setup();
  const r = check(s, [["x", "-", "true", "-"]], { LAND_CHECK_SKIP_SETUP: "0", LAND_CACHE_DIR: join(fixtureRoot({}), "cache"), LAND_MIN_FREE_GB: "99999999" });
  assert.equal(r.status, 75, r.stdout + r.stderr);
  assert.match(r.stderr, /^land-check: the machine has only \d+ GB free where \. is \(need 99999999\): .*the landing itself is not at fault$/m);
  assert.match(r.stdout, /disk +FAILED \(exit 75\)/);
  assert.match(r.stdout, /^land-check: FAILED \(exit 75\)/m);
  assert.doesNotMatch(r.stdout, /=== land-check: x:/, "no later step ran");
  // With room, the same check goes on past the disk step.
  const ok = check(s, [["x", "-", "true", "-"]], { LAND_CHECK_SKIP_SETUP: "0", LAND_CACHE_DIR: join(fixtureRoot({}), "cache"), LAND_MIN_FREE_GB: "0" });
  assert.match(ok.stdout, /--- land-check: disk ok/, ok.stdout + ok.stderr);
});

test("a plan with client gates needs the skew builds' floor plus the build growth free up front, or exits 75 at the disk step", { skip: SKIP }, () => {
  const s = setup();
  const cache = join(fixtureRoot({}), "cache");
  const gates = [["x", "-", "true", "-"], ["client gates", "tests", "true", "-"]];
  const setupEnv = { LAND_CHECK_SKIP_SETUP: "0", LAND_CACHE_DIR: cache, LAND_MIN_FREE_GB: "0" };
  const r = check(s, gates, { ...setupEnv, FIN_SKEW_MIN_FREE_GB: "99999990", LAND_BUILD_GROWTH_GB: "10" });
  assert.equal(r.status, 75, r.stdout + r.stderr);
  assert.match(r.stderr, /^land-check: the machine has only \d+ GB free at the target dir, needed 100000000 for a check with client gates \(the skew builds' 99999990 after the check's builds grow it by about 10, LAND_BUILD_GROWTH_GB\): .*the landing itself is not at fault$/m);
  assert.match(r.stdout, /disk +FAILED \(exit 75\)/);
  assert.doesNotMatch(r.stdout, /=== land-check: x:/, "no later step ran");
  // The same disk without client gates in the plan: only LAND_MIN_FREE_GB applies.
  const plain = check(s, [["x", "-", "true", "-"]], { ...setupEnv, FIN_SKEW_MIN_FREE_GB: "99999990", LAND_BUILD_GROWTH_GB: "10" });
  assert.match(plain.stdout, /--- land-check: disk ok/, plain.stdout + plain.stderr);
  assert.match(plain.stdout, /GB at the target dir \(need 0\)/);
  // With room, the need is logged and the end of the check logs the free disk left, to tune the growth.
  const ok = check(s, gates, { ...setupEnv, FIN_SKEW_MIN_FREE_GB: "0", LAND_BUILD_GROWTH_GB: "0" });
  assert.match(ok.stdout, /--- land-check: disk ok/, ok.stdout + ok.stderr);
  assert.match(ok.stdout, /GB at the target dir \(need 0\)/);
  assert.match(ok.stdout, /^land-check: free at the end: \d+ GB at the target dir$/m);
});

test("a growth or floor that is not whole GB is the host's settings: exit 75, not a rejection", { skip: SKIP }, () => {
  const s = setup();
  const r = check(s, [["client gates", "tests", "true", "-"]], { LAND_CHECK_SKIP_SETUP: "0", LAND_CACHE_DIR: join(fixtureRoot({}), "cache"), LAND_MIN_FREE_GB: "0", LAND_BUILD_GROWTH_GB: "20GB" });
  assert.equal(r.status, 75, r.stdout + r.stderr);
  assert.match(r.stderr, /LAND_BUILD_GROWTH_GB \(20GB\) must be whole GB: fix the host's settings/);
});

test("a step that exits 75 with the others passing exits the check 75, naming the step: the machine, not the branch", { skip: SKIP }, () => {
  const s = setup();
  const r = check(s, [["first", "-", "true"], ["skew builds", "-", "echo no room; exit 75"], ["last", "-", "true"]]);
  assert.equal(r.status, 75, r.stdout + r.stderr);
  assert.match(summary(r), /skew builds +FAILED \(exit 75\)/);
  assert.match(summary(r), /last +ok/, "the other steps still ran");
  assert.match(r.stdout, /^land-check: FAILED \(exit 75\)/m);
  assert.match(r.stdout, /^land-check: the machine is not fit for a check: skew builds \(/m);
});

test("a 75 step beside a step that exits 1 fails the check 1: the branch is at fault too", { skip: SKIP }, () => {
  const s = setup();
  const r = check(s, [["skew builds", "-", "exit 75"], ["gates", "-", "exit 1"]]);
  assert.equal(r.status, 1, r.stdout + r.stderr);
  assert.doesNotMatch(r.stdout, /the machine is not fit/);
  // Whatever the order, and for any other non-zero status.
  for (const steps of [[["gates", "-", "exit 1"], ["skew builds", "-", "exit 75"]], [["skew builds", "-", "exit 75"], ["other", "-", "exit 2"]]]) {
    assert.equal(check(s, steps).status, 1, JSON.stringify(steps));
  }
});

test("a step killed by a signal is not a machine fault, even beside a 75 step", { skip: SKIP }, () => {
  const s = setup();
  const r = check(s, [["skew builds", "-", "exit 75"], ["killed", "-", "exec sh -c 'kill -KILL $$'"]]);
  assert.equal(r.status, 1, r.stdout + r.stderr);
  assert.match(summary(r), /killed +FAILED \(exit 137\)/);
  assert.doesNotMatch(r.stdout, /the machine is not fit/);
});

test("a parallel group where one member exits 75 and the rest pass exits the check 75; with a failing member, 1", { skip: SKIP }, () => {
  const s = setup();
  const r = check(s, [["client gates", "tests", "exit 75", "-"], ["vitest", "tests", "true", "-"]]);
  assert.equal(r.status, 75, r.stdout + r.stderr);
  assert.match(summary(r), /client gates +FAILED \(exit 75\)/);
  assert.match(summary(r), /vitest +ok/);
  assert.match(r.stdout, /^land-check: the machine is not fit for a check: client gates \(/m);
  const mixed = check(s, [["client gates", "tests", "exit 75", "-"], ["vitest", "tests", "exit 1", "-"]]);
  assert.equal(mixed.status, 1, mixed.stdout + mixed.stderr);
  // Serial, as CI runs a group: the same verdicts.
  assert.equal(check(s, [["client gates", "tests", "exit 75", "-"], ["vitest", "tests", "true", "-"]], { LAND_CHECK_SERIAL: "1" }).status, 75);
});

test("a 75 step is never rerun (a machine fault is not a flake); a flaky one beside it still passes its rerun", { skip: SKIP }, () => {
  const s = setup();
  const count = join(s.target, "count");
  const r = check(s, [["rust tests", "tests", `echo x >> ${count}; exit 75`, `echo rerun >> ${count}`], ["other", "tests", "true", "-"]]);
  assert.equal(r.status, 75, r.stdout + r.stderr);
  assert.equal(readFileSync(count, "utf8"), "x\n", "ran once, no rerun");
  assert.doesNotMatch(r.stdout, /rerun of what failed/);
  // Beside a test step that fails then passes alone, the verdict is still the 75.
  testsList(s.root, s.target, [["t", binary(s.target, "flaky", 1, s.log)]]);
  const both = check(s, [RUST, ["skew builds", "tests", "exit 75", "-"]]);
  assert.equal(both.status, 75, both.stdout + both.stderr);
  assert.match(summary(both), /rust tests +ok \(1 failed then passed on rerun/);
});

test("LAND_CHECK_FAIL_FAST=1: the first failing step ends the check with its own verdict, 75 or 1", { skip: SKIP }, () => {
  const s = setup();
  assert.equal(check(s, [["a", "-", "exit 75"], ["b", "-", "true"]], { LAND_CHECK_FAIL_FAST: "1" }).status, 75);
  assert.equal(check(s, [["a", "-", "exit 1"], ["b", "-", "true"]], { LAND_CHECK_FAIL_FAST: "1" }).status, 1);
});

test("land-plan.mjs without cargo says so instead of `cargo metadata failed: undefined`", { skip: process.platform === "win32" && "/dev/null and a PATH-only environment (land runs on POSIX queue machines)" }, () => {
  const r = spawnSync(process.execPath, [fileURLToPath(new URL("./land-plan.mjs", import.meta.url)), "--changed", "/dev/null"], { cwd: fileURLToPath(new URL("..", import.meta.url)), encoding: "utf8", env: { PATH: onlyTools([]) } });
  assert.equal(r.status, 2);
  assert.match(r.stderr, /^land-check: cargo not found on PATH \(.*\): the queue machine's environment is broken, not this branch$/m);
});

test("FIN_NODE_TEST_PREBUILT=1 reaches the test group only, and only after a fin-node build:test that passed", { skip: SKIP }, () => {
  const seen = (buildStep) => {
    const s = setup();
    const mark = (n) => `echo "${n}=\${FIN_NODE_TEST_PREBUILT:-}" >> ${s.log}`;
    const steps = [
      ...(buildStep ? [["fin-node build:test", "-", buildStep]] : []),
      ["before", "-", mark("before")],
      ["a", "tests", mark("a")],
      ["b", "tests", mark("b")],
      ["after", "-", mark("after")],
    ];
    check(s, steps);
    return readFileSync(s.log, "utf8").trim().split("\n").sort();
  };
  assert.deepEqual(seen("true"), ["a=1", "after=", "b=1", "before="]);
  assert.deepEqual(seen("exit 1"), ["a=", "after=", "b=", "before="], "a failed build: vitest's setup builds");
  assert.deepEqual(seen(null), ["a=", "after=", "b=", "before="], "no build step: vitest's setup builds");
});

test("packages/fin-node/test/build.ts under FIN_NODE_TEST_PREBUILT=1: no build, the sweep still runs, missing files fail", { skip: SKIP }, () => {
  const build = fileURLToPath(new URL("../packages/fin-node/test/build.ts", import.meta.url));
  const native = fileURLToPath(new URL("../packages/fin-node/test/native/", import.meta.url));
  const run = (env, code = "m.default();") => {
    const bin = fixtureRoot({});
    const log = join(bin, "pnpm.log");
    writeFileSync(join(bin, "pnpm"), `#!/bin/sh\necho "pnpm $*" >> ${log}\n`);
    chmodSync(join(bin, "pnpm"), 0o755);
    const r = spawnSync(process.execPath, ["--input-type=module", "-e", `const m = await import(${JSON.stringify(build)}); ${code}`], {
      encoding: "utf8", env: { ...baseEnv, PATH: `${bin}:${process.env.PATH}`, ...env },
    });
    let calls = "";
    try {
      calls = readFileSync(log, "utf8").trim();
    } catch {
      // never called
    }
    return { r, calls };
  };
  assert.equal(run({ FIN_NODE_TEST_PREBUILT: "" }).calls, "pnpm --filter @finisher/fin-node build:test");
  assert.match(readFileSync(build, "utf8"), /sweepLeftovers\(\);\n.*\n {2}if \(process\.env\.FIN_NODE_TEST_PREBUILT === "1"\) return checkPrebuilt\(\);/);
  // The files the skip relies on: all there, or each missing one named.
  const full = fixtureRoot({ "fin-node.linux-x64-gnu.node": "", "fin-workers": "", "fin-sandbox-exec": "" });
  const empty = fixtureRoot({ "fin-workers.exe": "" });
  const m = run({}, `console.log(JSON.stringify([m.missingPrebuilt(${JSON.stringify(full)}, "linux"), m.missingPrebuilt(${JSON.stringify(empty)}, "win32")]));`);
  const [none, some] = JSON.parse(m.r.stdout);
  assert.deepEqual(none, []);
  assert.deepEqual(some, [join(empty, "*.node"), join(empty, "fin-sandbox-exec.exe")]);
  // This checkout has no test build: the prebuilt promise fails setup, naming the files and the variable.
  if (missingHere(native)) {
    const bad = run({ FIN_NODE_TEST_PREBUILT: "1" });
    assert.notEqual(bad.r.status, 0);
    assert.equal(bad.calls, "", "no build");
    assert.match(bad.r.stderr, /FIN_NODE_TEST_PREBUILT=1 skips fin-node's test-hooks build, but it is missing: .*fin-workers/);
  }
});
const missingHere = (dir) => {
  try {
    return !readdirSync(dir).includes("fin-workers");
  } catch {
    return true;
  }
};

/** The check's failure summary ($LAND_FAILURES_OUT) after a run of `steps`. */
function failuresAfter(s, steps, env = {}) {
  const out = join(fixtureRoot({}), "failures.json");
  writeFileSync(out, "stale");
  const r = check(s, steps, { LAND_FAILURES_OUT: out, ...env });
  return { r, f: JSON.parse(readFileSync(out, "utf8")) };
}

test("LAND_FAILURES_OUT: empty on a pass, written over a stale one", { skip: SKIP }, () => {
  const s = setup();
  const { r, f } = failuresAfter(s, [["gates", "-", "true"]]);
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.deepEqual(f, { steps: [], rustCrates: [], vitestFiles: [], other: false });
});

test("LAND_FAILURES_OUT names the crates whose tests still failed after the rerun, not the flaky ones", { skip: SKIP }, () => {
  const s = setup();
  testsList(s.root, s.target, [["t", binary(s.target, "broken", 5, s.log)]]);
  const { r, f } = failuresAfter(s, [RUST]);
  assert.equal(r.status, 1);
  assert.deepEqual(f, { steps: ["rust tests"], rustCrates: ["fin-a"], vitestFiles: [], other: false });
  const t = setup();
  testsList(t.root, t.target, [["t", binary(t.target, "flaky", 1, t.log)]]);
  const ok = failuresAfter(t, [RUST, ["gates", "-", "exit 1"]]);
  assert.equal(ok.r.status, 1);
  assert.deepEqual(ok.f, { steps: ["gates"], rustCrates: [], vitestFiles: [], other: true }, "the flaky binary passed on its rerun: only the gate counts");
});

test("LAND_FAILURES_OUT names the vitest files that failed twice", { skip: SKIP }, () => {
  const s = setup();
  const [step, env] = fakeVitest(s, [failedA, { report: [[A, [[BIND, "failed"]]]], exit: 1 }]);
  const { r, f } = failuresAfter(s, [step], env);
  assert.equal(r.status, 1);
  assert.deepEqual(f, { steps: ["vitest"], rustCrates: [], vitestFiles: [A], other: false });
});

test("a step of a parallel group killed by a signal, its row never written, fails the check and is named", { skip: SKIP }, () => {
  const s = setup();
  // Kills the group's job that runs the step (the parent of the step's own shell), as a signal would. `exec sh`
  // takes over the step's process, so sh's $PPID is that job, however many subshells this bash nests (3.2 on
  // macOS forks fewer than 5.x); no $BASHPID, which bash 3.2 lacks.
  const kill = "exec sh -c 'kill -TERM $PPID; sleep 1'";
  const r = check(s, [["slow", "tests", kill, "-"], ["fast", "tests", "true", "-"]]);
  assert.notEqual(r.status, 0, r.stdout + r.stderr);
  assert.match(summary(r), /slow +FAILED: killed before it finished/);
  assert.match(summary(r), /fast +ok/);
  assert.match(summary(r), /land-check: FAILED/);
  assert.doesNotMatch(r.stdout, /land-check: passed/);
});

test("a signal to the whole check (a timeout, a watchdog) fails it with 128+n, naming the steps it cut short", { skip: SKIP }, async () => {
  const s = setup();
  const started = join(fixtureRoot({}), "started");
  const file = join(fixtureRoot({ "steps.tsv": `slow\ttests\ttouch ${started}; sleep 30\t-\nfast\ttests\ttrue\t-\n` }), "steps.tsv");
  const child = spawn("bash", ["-e", "-o", "pipefail", "scripts/land-check.sh"], {
    cwd: s.root, detached: true,
    env: { ...baseEnv, LAND_BASE: "HEAD", LAND_HEAD: "HEAD", LAND_CHECK_STEPS: file, LAND_CHECK_SKIP_SETUP: "1", LAND_CARGO_TARGET_DIR: s.target, CARGO_TARGET_DIR: s.target },
  });
  let out = "";
  child.stdout.on("data", (d) => (out += d));
  child.stderr.on("data", (d) => (out += d));
  const done = new Promise((resolve) => child.on("close", (code) => resolve(code)));
  for (let i = 0; i < 200 && !existsSync(started); i++) await new Promise((r) => setTimeout(r, 50));
  assert.ok(existsSync(started), out);
  await new Promise((r) => setTimeout(r, 300)); // the fast step's row is written by now
  process.kill(-child.pid, "SIGTERM");
  assert.equal(await done, 143, out);
  const tail = out.slice(out.indexOf("land-check summary"));
  assert.match(tail, /slow +FAILED: killed before it finished/);
  assert.match(tail, /fast +ok/);
  assert.match(out, /killed by SIGTERM/);
  assert.match(out, /=== land-check: cut short, the log so far:\n\n=== land-check: slow: touch /, "the killed group's logs are printed");
  assert.match(tail, /land-check: FAILED \(exit 143\)/);
  assert.doesNotMatch(out, /land-check: passed/);
});

// The tests group holds the host: land-runner passes LAND_TESTS_ACTIVE_FILE, `heavy` reads it.
const markerSteps = (seen) => [
  ["before", "-", `test ! -e "$LAND_TESTS_ACTIVE_FILE" && echo before-none >> ${seen}`],
  ["vitest", "tests", `p=$(cat "$LAND_TESTS_ACTIVE_FILE") && kill -0 "$p" && echo "in-group $p" >> ${seen}`, "-"],
  ["client gates", "tests", `test -s "$LAND_TESTS_ACTIVE_FILE" && echo in-group-2 >> ${seen}`, "-"],
  ["after", "-", `test ! -e "$LAND_TESTS_ACTIVE_FILE" && echo after-none >> ${seen}`],
];

test("the tests group's marker holds the check's PID while the group runs, and only then", { skip: SKIP }, () => {
  const s = setup();
  const dir = fixtureRoot({});
  const marker = join(dir, "heavy", "land-tests.active");
  const seen = join(dir, "seen");
  const r = check(s, markerSteps(seen), { LAND_TESTS_ACTIVE_FILE: marker, LAND_ENTRIES: "1" });
  assert.equal(r.status, 0, r.stdout + r.stderr);
  const lines = readFileSync(seen, "utf8").trim().split("\n");
  assert.ok(lines.includes("before-none") && lines.includes("after-none") && lines.includes("in-group-2"), lines.join("|"));
  assert.match(lines.find((l) => l.startsWith("in-group ")) ?? "", /^in-group [1-9][0-9]*$/);
  assert.equal(existsSync(marker), false, "removed after the check");
});

test("the marker is removed after a failing tests group, and never written for another group or without the env", { skip: SKIP }, () => {
  const s = setup();
  const dir = fixtureRoot({});
  const marker = join(dir, "land-tests.active");
  const failed = check(s, [["vitest", "tests", "exit 1", "-"], ["after", "-", `test ! -e "${marker}"`]], { LAND_TESTS_ACTIVE_FILE: marker, LAND_ENTRIES: "1", LAND_CHECK_NO_RERUN: "1" });
  assert.equal(failed.status, 1, failed.stdout + failed.stderr);
  assert.match(summary(failed), /after +ok/);
  assert.equal(existsSync(marker), false);
  const other = check(s, [["a", "builds", `test ! -e "${marker}"`, "-"], ["b", "builds", "true", "-"]], { LAND_TESTS_ACTIVE_FILE: marker, LAND_ENTRIES: "1" });
  assert.equal(other.status, 0, other.stdout + other.stderr);
  const off = check(s, [["vitest", "tests", 'test -z "${LAND_TESTS_ACTIVE_FILE:-}"', "-"], ["b", "tests", "true", "-"]]);
  assert.equal(off.status, 0, off.stdout + off.stderr);
});

test("a check killed while its tests group runs removes its marker", { skip: SKIP }, () => {
  const s = setup();
  const marker = join(fixtureRoot({}), "land-tests.active");
  // The step signals the check itself (the marker's PID), as a timeout would.
  const r = check(s, [["vitest", "tests", `kill -TERM "$(cat "$LAND_TESTS_ACTIVE_FILE")"; sleep 5`, "-"], ["b", "tests", "sleep 5", "-"]], { LAND_TESTS_ACTIVE_FILE: marker, LAND_ENTRIES: "1" });
  assert.equal(r.status, 143, r.stdout + r.stderr);
  assert.equal(existsSync(marker), false, "removed on the way out");
});

test("a presubmit never writes the marker, and a live check's marker is neither taken nor removed", { skip: SKIP }, () => {
  const s = setup();
  const marker = join(fixtureRoot({}), "land-tests.active");
  const pre = check(s, [["vitest", "tests", `test ! -e "${marker}"`, "-"], ["b", "tests", "true", "-"]], { LAND_TESTS_ACTIVE_FILE: marker, LAND_ENTRIES: "1", LAND_PRESUBMIT_RESULT: join(fixtureRoot({}), "r") });
  assert.equal(pre.status, 0, pre.stdout + pre.stderr);
  const other = spawn("sleep", ["30"]);
  try {
    writeFileSync(marker, `${other.pid}\n`);
    const r = check(s, [["vitest", "tests", `test "$(cat "${marker}")" = ${other.pid}`, "-"], ["b", "tests", "true", "-"]], { LAND_TESTS_ACTIVE_FILE: marker, LAND_ENTRIES: "1" });
    assert.equal(r.status, 0, r.stdout + r.stderr);
    assert.match(r.stderr, /another check \(pid \d+\) holds the tests-group marker/);
    assert.equal(readFileSync(marker, "utf8").trim(), String(other.pid), "the other check's marker stays");
  } finally {
    other.kill();
  }
});

test("a serial tests group killed leaves at most a marker whose PID is gone (heavy ignores it)", { skip: SKIP }, () => {
  const s = setup();
  const marker = join(fixtureRoot({}), "land-tests.active");
  const r = check(s, [["vitest", "tests", `kill -TERM "$(cat "$LAND_TESTS_ACTIVE_FILE")"; sleep 1`, "-"], ["b", "tests", "true", "-"]], { LAND_TESTS_ACTIVE_FILE: marker, LAND_ENTRIES: "1", LAND_CHECK_SERIAL: "1" });
  assert.notEqual(r.status, 0, r.stdout + r.stderr);
  if (existsSync(marker)) {
    const pid = Number(readFileSync(marker, "utf8").trim());
    assert.throws(() => process.kill(pid, 0), "a leftover names a process that is gone");
  }
});

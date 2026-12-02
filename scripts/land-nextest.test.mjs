import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fixtureRoot } from "./gate-helpers.mjs";
import { nextestArgs, nextestVerdict, parseJunit, rerunFilter, rerunRefusal, runnerChoice, selection } from "./land-nextest.mjs";
import { fileURLToPath } from "node:url";

// The runner exports its LAND_* settings (land.env) into the check, and so into these tests: drop them, so a
// setting such as LAND_CHECK_SERIAL=1 on the queue host cannot change what a test asserts.
const baseEnv = Object.fromEntries(Object.entries(process.env).filter(([k]) => !k.startsWith("LAND_")));

const SKIP = process.platform === "win32" && "sh fake cargo";
const SCRIPT = fileURLToPath(new URL("./land-rust-tests.mjs", import.meta.url));

/** A JUnit report as nextest writes it: [binary id, test, "ok" | "failure" | "error"]… */
const junit = (cases) => `<?xml version="1.0" encoding="UTF-8"?>
<testsuites name="nextest-run" tests="${cases.length}" failures="0" errors="0">
${cases.map(([bin, t, st]) => `  <testsuite name="${bin}" tests="1"><testcase name="${t}" classname="${bin}" timestamp="2026-11-28T10:00:00Z" time="0.01">${st === "ok" ? "" : `<${st} message="boom" type="test failure">thread panicked &amp; &lt;failed&gt;</${st}><system-out>out</system-out>`}</testcase></testsuite>`).join("\n")}
</testsuites>
`;

test("the selection is a filterset over packages (never -p), with matcher text escaped", () => {
  assert.equal(selection(["fin-core", "fin-store"]), "package(fin-core) | package(fin-store)");
  assert.deepEqual(nextestArgs(selection(["fin-errors"])), ["nextest", "run", "--release", "--no-fail-fast", "--profile", "land", "--retries", "0", "--no-tests=warn", "-E", "package(fin-errors)"]);
  // The rerun is serial and strict about an empty selection; both ignore NEXTEST_RETRIES.
  assert.deepEqual(nextestArgs("x", { serial: true }), ["nextest", "run", "--release", "--no-fail-fast", "--profile", "land", "--retries", "0", "-j", "1", "-E", "x"]);
  // With the build step's reuse metadata: no cargo build options, so no build in the test group.
  const r = nextestArgs("x", { targetDir: "/t", reuse: true });
  assert.deepEqual(r.slice(0, 6), ["nextest", "run", "--binaries-metadata", join("/t", "land-nextest-binaries.json"), "--cargo-metadata", join("/t", "land-nextest-cargo.json")]);
  assert.ok(!r.includes("--release"));
});

test("the failed list comes from nextest's JUnit report: (binary id, test name), failures and errors", () => {
  const cases = parseJunit(junit([["fin-core::ops", "a::b", "ok"], ["fin-core::ops", "c::d", "failure"], ["fin-store", "lease::e", "error"]]));
  assert.deepEqual(cases, [
    { binaryId: "fin-core::ops", name: "a::b", ok: true },
    { binaryId: "fin-core::ops", name: "c::d", ok: false },
    { binaryId: "fin-store", name: "lease::e", ok: false, error: true },
  ]);
  assert.deepEqual(parseJunit('<testcase name="x &amp; y" classname="b"/>'), [{ binaryId: "b", name: "x & y", ok: true }]);
});

test("the rerun filter names exactly the failed pairs; its verdict needs a clean exit and every one passing", () => {
  const failed = [{ binaryId: "fin-core::ops", name: "c::d" }, { binaryId: "fin-x::bin/t", name: "odd(name), here" }];
  assert.equal(rerunFilter(failed), "(binary_id(=fin-core::ops) & test(=c::d)) | (binary_id(=fin-x::bin/t) & test(=odd\\(name\\)\\, here))");
  const pass = failed.map((f) => ({ ...f, ok: true }));
  assert.deepEqual(nextestVerdict(failed, pass, 0), { flaky: failed, again: [], ok: true });
  assert.equal(nextestVerdict(failed, pass, 100).ok, false, "a non-zero exit never passes");
  assert.deepEqual(nextestVerdict(failed, [pass[0]], 0).again, [failed[1]], "a test the rerun did not report did not pass");
});

test("runnerChoice: nextest when installed; LAND_RUST_RUNNER=cargo or a missing nextest keeps the binary runner", () => {
  assert.deepEqual(runnerChoice({}, () => true), { runner: "nextest" });
  assert.deepEqual(runnerChoice({ LAND_RUST_RUNNER: "cargo" }, () => true), { runner: "cargo" });
  const missing = runnerChoice({}, () => false);
  assert.equal(missing.runner, "cargo");
  assert.match(missing.note, /cargo-nextest is not installed/);
});

/**
 * A target dir with one built test binary (that passes) and a fake `cargo` whose `nextest
 * --version` exits `installed ? 0 : 1` and whose n-th `nextest run` writes `reports[n]` as the
 * JUnit report and exits `exits[n]`. Each call is logged.
 */
function setup({ installed = true, reports = [], exits = [] } = {}) {
  const root = fixtureRoot({ "crates/fin-a/Cargo.toml": "[package]\nname = \"fin-a\"\n" });
  const target = fixtureRoot({});
  const log = join(target, "cargo.log");
  reports.forEach((r, i) => writeFileSync(join(target, `junit-${i + 1}.xml`), r));
  const exe = join(target, "bin-a");
  writeFileSync(exe, `#!/bin/sh\necho "binary $*" >> ${log}\n`);
  chmodSync(exe, 0o755);
  writeFileSync(join(target, "land-tests.json"), JSON.stringify({ tests: [{ crate: "fin-a", manifest: join(root, "crates/fin-a/Cargo.toml"), target: "t", src: join(root, "crates/fin-a/tests/t.rs"), exe }], linked: [] }));
  const bin = fixtureRoot({});
  writeFileSync(join(bin, "cargo"), `#!/bin/sh
echo "cargo $*" >> ${log}
[ "$1 $2" = "nextest --version" ] && exit ${installed ? 0 : 1}
if [ "$1 $2" = "nextest run" ]; then
  n=$(cat ${target}/n 2>/dev/null || echo 0); n=$((n + 1)); echo $n > ${target}/n
  mkdir -p ${target}/nextest/land
  [ -f ${target}/junit-$n.xml ] && cp ${target}/junit-$n.xml ${target}/nextest/land/junit.xml
  case $n in ${exits.map((e, i) => `${i + 1}) exit ${e} ;;`).join(" ")} esac
fi
exit 0
`);
  chmodSync(join(bin, "cargo"), 0o755);
  const go = (args, env = {}) => spawnSync(process.execPath, [SCRIPT, ...args], { encoding: "utf8", env: { ...baseEnv, PATH: `${bin}:${process.env.PATH}`, CARGO_TARGET_DIR: target, ...env } });
  const calls = () => readFileSync(log, "utf8").trim().split("\n");
  return { target, go, calls };
}

test("run goes through nextest with the package filterset and records the failed tests from its report", { skip: SKIP }, () => {
  const s = setup({ reports: [junit([["fin-a::t", "ok_one", "ok"], ["fin-a::t", "flaky_one", "failure"]])], exits: [100] });
  const r = s.go(["run", "fin-a"]);
  assert.equal(r.status, 1, r.stdout + r.stderr);
  const tool = `--tool-config-file land-check:${join(s.target, "land-nextest-tool.toml")}`;
  assert.ok(s.calls().includes(`cargo nextest run --release --no-fail-fast --profile land --retries 0 --no-tests=warn ${tool} -E package(fin-a)`), s.calls().join("\n"));
  // nextest's store (the JUnit report) goes to the target dir, never the checkout's target/.
  assert.equal(readFileSync(join(s.target, "land-nextest-tool.toml"), "utf8"), `[store]\ndir = ${JSON.stringify(join(s.target, "nextest"))}\n`);
  assert.ok(!s.calls().some((c) => c.startsWith("binary")), "the binary runner did not run");
  assert.deepEqual(JSON.parse(readFileSync(join(s.target, "land-tests-failed.json"), "utf8")), { runner: "nextest", tests: [{ binaryId: "fin-a::t", name: "flaky_one" }], refuse: null });
  assert.match(r.stdout, /FAILED fin-a::t flaky_one/);
  const t = setup({ reports: [junit([["fin-a::t", "flaky_one", "failure"]])], exits: [100] });
  const named = join(t.target, "failed.txt");
  t.go(["run", "fin-a"], { LAND_FAILED_FILE: named });
  assert.equal(readFileSync(named, "utf8"), "fin-a::t flaky_one\n", "named for land-check's closing block");
});

test("a nextest failure its report pins on no test (a build or listing error) fails, and leaves nothing to rerun", { skip: SKIP }, () => {
  const s = setup({ exits: [101] });
  const r = s.go(["run", "fin-a"]);
  assert.equal(r.status, 1);
  assert.match(r.stdout, /cargo nextest exited 101, not 100 \(its code for failed tests\): a build, listing or setup error: no rerun can help/);
  const rr = s.go(["rerun"]);
  assert.equal(rr.status, 1);
  assert.match(rr.stdout, /no rerun: cargo nextest exited 101/);
});

test("rerun runs exactly the failed tests, serially, and passes only when they pass with a clean exit", { skip: SKIP }, () => {
  const first = junit([["fin-a::t", "flaky_one", "failure"]]);
  const s = setup({ reports: [first, junit([["fin-a::t", "flaky_one", "ok"]])], exits: [100, 0] });
  assert.equal(s.go(["run", "fin-a"]).status, 1);
  const flaky = join(s.target, "flaky.txt");
  const r = s.go(["rerun"], { LAND_FLAKY_FILE: flaky });
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.equal(s.calls().at(-1), `cargo nextest run --release --no-fail-fast --profile land --retries 0 -j 1 --tool-config-file land-check:${join(s.target, "land-nextest-tool.toml")} -E (binary_id(=fin-a::t) & test(=flaky_one))`);
  assert.match(r.stdout, /\nFLAKY: fin-a::t flaky_one\n/);
  assert.equal(readFileSync(flaky, "utf8"), "fin-a::t flaky_one\n");
  const t = setup({ reports: [first, first], exits: [100, 100] });
  t.go(["run", "fin-a"]);
  const again = t.go(["rerun"]);
  assert.equal(again.status, 1);
  assert.match(again.stdout, /FAILED again fin-a::t flaky_one/);
  const u = setup({ reports: [first, junit([["fin-a::t", "flaky_one", "ok"]])], exits: [100, 101] });
  u.go(["run", "fin-a"]);
  assert.equal(u.go(["rerun"]).status, 1, "every test passed but nextest exited 101");
});

test("without nextest, or with LAND_RUST_RUNNER=cargo, run uses the binary runner", { skip: SKIP }, () => {
  const s = setup({ installed: false });
  const r = s.go(["run", "fin-a"]);
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.match(r.stdout, /cargo-nextest is not installed: running the test binaries directly/);
  assert.ok(s.calls().some((c) => c.startsWith("binary")));
  assert.ok(!s.calls().some((c) => c.startsWith("cargo nextest run")));
  const t = setup({ installed: true });
  const q = t.go(["run", "fin-a"], { LAND_RUST_RUNNER: "cargo" });
  assert.equal(q.status, 0);
  assert.ok(!t.calls().some((c) => c.startsWith("cargo nextest")), "not even asked for its version");
  assert.ok(t.calls().some((c) => c.startsWith("binary")));
});

test(".config/nextest.toml has the land profile's JUnit report", () => {
  const toml = readFileSync(new URL("../.config/nextest.toml", import.meta.url), "utf8");
  assert.match(toml, /^\[profile\.land\]\nretries = 0\n\n\[profile\.land\.junit\]\npath = "junit\.xml"$/m);
});

test("LAND_RUST_RUNNER=nextest without nextest is the machine's fault: run exits 2, no fallback", { skip: SKIP }, () => {
  assert.equal(runnerChoice({ LAND_RUST_RUNNER: "nextest", PATH: "/x" }, () => false).runner, "none");
  const s = setup({ installed: false });
  const r = s.go(["run", "fin-a"], { LAND_RUST_RUNNER: "nextest" });
  assert.equal(r.status, 2);
  assert.match(r.stdout, /cargo-nextest not found on PATH .*: the queue machine's environment is broken, not this branch/);
  assert.ok(!s.calls().some((c) => c.startsWith("binary")), "no fallback");
});

test("build writes nextest's reuse metadata; run and rerun then pass it and build nothing", { skip: SKIP }, () => {
  const s = setup({ reports: [junit([["fin-a::t", "x", "failure"]]), junit([["fin-a::t", "x", "ok"]])], exits: [100, 0] });
  const meta = JSON.stringify({ packages: [], target_directory: s.target, workspace_root: "/w" });
  // A fake cargo for the build: metadata, a `test --no-run` that builds no test but the make_fixture example
  // (land-rust-tests.mjs requires it, #1034), a binaries list.
  const example = JSON.stringify({ reason: "compiler-artifact", manifest_path: "/w/Cargo.toml", profile: { test: false }, target: { name: "make_fixture", kind: ["example"], src_path: "/w/examples/make_fixture.rs" }, executable: "/t/release/examples/make_fixture" });
  const bin = fixtureRoot({});
  writeFileSync(join(bin, "cargo"), `#!/bin/sh
case "$1 $2" in
  "nextest --version") exit 0 ;;
  "nextest list") echo '{"rust-build-meta":{},"rust-binaries":{}}'; exit 0 ;;
esac
[ "$1" = metadata ] && { echo '${meta}'; exit 0; }
[ "$1" = test ] && echo '${example}'
exit 0
`);
  chmodSync(join(bin, "cargo"), 0o755);
  const b = spawnSync(process.execPath, [SCRIPT, "build"], { encoding: "utf8", env: { ...baseEnv, PATH: `${bin}:${process.env.PATH}`, CARGO_TARGET_DIR: s.target } });
  assert.equal(b.status, 0, b.stderr);
  assert.equal(readFileSync(join(s.target, "land-nextest-binaries.json"), "utf8").trim(), '{"rust-build-meta":{},"rust-binaries":{}}');
  assert.equal(JSON.parse(readFileSync(join(s.target, "land-nextest-cargo.json"), "utf8")).target_directory, s.target);
  // land-tests.json came from the fake build's empty output: put the test list back for `run`.
  writeFileSync(join(s.target, "land-tests.json"), JSON.stringify({ tests: [{ crate: "fin-a", exe: "/x" }], linked: [] }));
  s.go(["run", "fin-a"]);
  s.go(["rerun"]);
  const runs = s.calls().filter((c) => c.startsWith("cargo nextest run"));
  assert.equal(runs.length, 2);
  for (const c of runs) {
    assert.match(c, /^cargo nextest run --binaries-metadata \S+land-nextest-binaries\.json --cargo-metadata \S+land-nextest-cargo\.json /);
    assert.doesNotMatch(c, /--release/);
  }
});

test("rerunRefusal: only exit 100 with every failure a named <failure> case may rerun", () => {
  const fail = junit([["fin-a::t", "x", "failure"], ["fin-a::t", "y", "ok"]]);
  assert.equal(rerunRefusal(0, null), null);
  assert.equal(rerunRefusal(100, fail), null);
  for (const code of [4, 96, 101, 104, 1]) assert.match(rerunRefusal(code, fail), new RegExp(`exited ${code}, not 100`), String(code));
  assert.match(rerunRefusal(100, null), /no JUnit report/);
  assert.match(rerunRefusal(100, junit([["fin-a::t", "x", "failure"], ["fin-b", "y", "error"]])), /could not run fin-b y \(a JUnit <error>/);
  const suiteError = fail.replace("</testsuites>", '<testsuite name="fin-c" tests="0"><error message="binary crashed"/></testsuite>\n</testsuites>');
  assert.match(rerunRefusal(100, suiteError), /an error outside any test case/);
  assert.match(rerunRefusal(100, junit([["fin-a::t", "y", "ok"]])), /names no failed test/);
});

test("a run that failed beyond its failed tests is never rerun, even if those tests would pass", { skip: SKIP }, () => {
  const named = junit([["fin-a::t", "flaky_one", "failure"]]);
  const pass = junit([["fin-a::t", "flaky_one", "ok"]]);
  for (const [first, exit, why] of [
    [named, 104, /exited 104, not 100/],
    [named, 96, /exited 96, not 100/],
    [junit([["fin-a::t", "flaky_one", "failure"], ["fin-b", "spawn", "error"]]), 100, /could not run fin-b spawn/],
  ]) {
    const s = setup({ reports: [first, pass], exits: [exit, 0] });
    const named2 = join(s.target, "failed.txt");
    assert.equal(s.go(["run", "fin-a"], { LAND_FAILED_FILE: named2 }).status, 1);
    assert.match(readFileSync(named2, "utf8"), /\(not a test\) /, "the closing block names the non-test failure");
    const r = s.go(["rerun"]);
    assert.equal(r.status, 1, String(exit));
    assert.match(r.stdout, new RegExp(`no rerun: .*${why.source}`));
    assert.equal(s.calls().filter((c) => c.startsWith("cargo nextest run")).length, 1, "nothing ran again");
  }
});

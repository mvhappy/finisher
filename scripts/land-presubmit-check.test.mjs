// land-presubmit-check.sh, land submit's slow phase: docs vs code, the Check: line it records, the
// skip, the target dir, with a fake planner and a fake land-check.sh.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, readFileSync, rmSync, symlinkSync, utimesSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fixtureRoot } from "./gate-helpers.mjs";

// land's and the host's settings must not reach these tests.
const baseEnv = Object.fromEntries(Object.entries(process.env).filter(([k]) => !k.startsWith("LAND_") && k !== "CARGO_TARGET_DIR"));
const SKIP = process.platform === "win32" && "bash runner";
const here = (f) => readFileSync(new URL(`./${f}`, import.meta.url), "utf8");

const PLAN = `if (process.env.FAKE_PLAN_FAIL) process.exit(2);
if (!process.argv.includes("--class")) process.exit(9);
console.log(process.env.FAKE_CLASS);
`;
const CHECK = `printf 'base=%s head=%s target=%s linked=%s\\n' "$LAND_BASE" "$LAND_HEAD" "$LAND_CARGO_TARGET_DIR" "$(test -L node_modules && echo yes || echo no)" > "$FAKE_LOG"
if [ -n "\${FAKE_FAIL:-}" ]; then
  printf '{"steps":["rust tests"],"rustCrates":["fin-a"],"vitestFiles":["apps/x/a.test.ts"],"other":false}' > "$LAND_FAILURES_OUT"
  echo "land-check: FAILED"; exit 1
fi
echo "land-check: passed"
`;

function setup() {
  const root = fixtureRoot({
    "scripts/land-presubmit-check.sh": here("land-presubmit-check.sh"),
    "scripts/land-plan.mjs": PLAN,
    "scripts/land-check.sh": CHECK,
    "scripts/land-submodules.sh": here("land-submodules.sh"),
    "package.json": "{}",
  });
  const git = (...a) => spawnSync("git", ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", ...a], { cwd: root, encoding: "utf8" });
  git("init", "-q");
  git("add", "-A");
  git("commit", "-q", "-m", "x");
  const head = git("rev-parse", "HEAD").stdout.trim();
  const out = fixtureRoot({ "nm/marker": "x" });
  symlinkSync(join(out, "nm"), join(root, "node_modules"));
  return { root, head, log: join(out, "check.log"), result: join(out, "result"), home: join(out, "home") };
}

// LAND_TEST_BASH: the bash to run it with, e.g. macOS's /bin/bash 3.2.
const BASH = process.env.LAND_TEST_BASH || "bash";
// The check runs on Linux only; a `uname` on PATH that answers `os` lets these tests run its Linux path
// on any host (macOS included), and its other path too.
function unameDir(os) {
  const dir = fixtureRoot({ uname: `#!/bin/sh\necho ${os}\n` });
  chmodSync(join(dir, "uname"), 0o755);
  return dir;
}
const LINUX = unameDir("Linux");

function run(s, env = {}, { os = LINUX } = {}) {
  return spawnSync(BASH, ["scripts/land-presubmit-check.sh"], {
    cwd: s.root, encoding: "utf8",
    env: { ...baseEnv, PATH: `${os}:${process.env.PATH}`, HOME: s.home, LAND_BASE: s.head, LAND_HEAD: s.head, LAND_BRANCH: BRANCH, LAND_SUBMITTER: "l4", LAND_PRESUBMIT_RESULT: s.result, FAKE_LOG: s.log, FAKE_CLASS: "code", ...env },
  });
}
const BRANCH = "l4/some branch";
const DIR = (root) => `${root}/presubmit-l4-some-branch-${spawnSync("git", ["hash-object", "--stdin"], { input: BRANCH, encoding: "utf8" }).stdout.slice(0, 8)}`;
const result = (s) => (existsSync(s.result) ? readFileSync(s.result, "utf8") : "");

test("a docs-only range runs no land-check and records that", { skip: SKIP }, () => {
  const s = setup();
  const r = run(s, { FAKE_CLASS: "docs" });
  assert.equal(r.status, 0, r.stderr);
  assert.match(r.stdout, /a docs-only range: no land-check/);
  assert.equal(existsSync(s.log), false);
  assert.equal(result(s), "Check: not needed: a docs-only range\n");
});

test("a code range runs land-check in the branch's own target dir, with a real install, and records the green check", { skip: SKIP }, () => {
  const s = setup();
  const r = run(s, { CARGO_TARGET_DIR: "/lane/target" });
  assert.equal(r.status, 0, r.stderr);
  const dir = DIR(`${s.home}/.cache/fin-targets`);
  assert.equal(readFileSync(s.log, "utf8"), `base=${s.head} head=${s.head} target=${dir} linked=no\n`);
  assert.equal(result(s), `Check: land-check green at ${s.head} (branch ${s.head} on ${s.head})\n`);
  assert.equal(existsSync(dir), false, "a green check removes its target dir");
});

test("a red check keeps the branch's target dir; one untouched for a week goes", { skip: SKIP }, () => {
  const s = setup();
  const root = fixtureRoot({});
  const old = join(root, "presubmit-gone-12345678");
  mkdirSync(old);
  utimesSync(old, new Date(Date.now() - 8 * 86400e3), new Date(Date.now() - 8 * 86400e3));
  mkdirSync(join(root, "presubmit-recent-12345678"));
  assert.equal(run(s, { FAKE_FAIL: "1", LAND_PRESUBMIT_TARGET_ROOT: root }).status, 1);
  assert.ok(existsSync(DIR(root)));
  assert.equal(existsSync(old), false);
  assert.ok(existsSync(join(root, "presubmit-recent-12345678")));
});

test("a plan that fails counts as code, as in land-runner", { skip: SKIP }, () => {
  const s = setup();
  assert.equal(run(s, { FAKE_PLAN_FAIL: "1", FAKE_CLASS: "docs" }).status, 0);
  assert.ok(existsSync(s.log));
});

test("--skip-check records who skipped it and runs nothing", { skip: SKIP }, () => {
  const s = setup();
  const r = run(s, { LAND_PRESUBMIT_SKIP_CHECK: "1" });
  assert.equal(r.status, 0, r.stderr);
  assert.equal(existsSync(s.log), false);
  assert.match(result(s), /^Check: skipped by l4 at \d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ\n$/);
});

test("a red check fails, records nothing and ends with what failed", { skip: SKIP }, () => {
  const s = setup();
  const r = run(s, { FAKE_FAIL: "1" });
  assert.equal(r.status, 1);
  assert.equal(result(s), "");
  assert.match(r.stdout, /land-check failed:\n {2}steps: rust tests\n {2}Rust crates: fin-a\n {2}vitest files: apps\/x\/a\.test\.ts\n$/);
});

test("a green check of a merge names the merge, the branch commit and the target", { skip: SKIP }, () => {
  const s = setup();
  const git = (...a) => spawnSync("git", ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", ...a], { cwd: s.root, encoding: "utf8" });
  git("checkout", "-q", "-b", "br");
  git("commit", "-q", "--allow-empty", "-m", "branch");
  const branch = git("rev-parse", "HEAD").stdout.trim();
  git("checkout", "-q", "-");
  git("commit", "-q", "--allow-empty", "-m", "target");
  const base = git("rev-parse", "HEAD").stdout.trim();
  git("checkout", "-q", "br");
  git("merge", "-q", "--no-ff", "--no-edit", base);
  const merged = git("rev-parse", "HEAD").stdout.trim();
  const r = run(s, { LAND_BASE: base, LAND_HEAD: merged });
  assert.equal(r.status, 0, r.stderr);
  assert.equal(result(s), `Check: land-check green at ${merged} (branch ${branch} on ${base})\n`);
});

test("a code range off Linux runs no land-check and records nothing", { skip: SKIP }, () => {
  const s = setup();
  const r = run(s, {}, { os: unameDir("Darwin") });
  assert.equal(r.status, 0, r.stderr);
  assert.match(r.stdout, /land-check runs on Linux only/);
  assert.ok(!existsSync(s.log), "land-check did not run");
  assert.equal(result(s), "");
});

test("--skip-check skips before the docs and platform tests", { skip: SKIP }, () => {
  const s = setup();
  const r = run(s, { LAND_PRESUBMIT_SKIP_CHECK: "1", FAKE_CLASS: "docs" });
  assert.equal(r.status, 0, r.stderr);
  assert.match(result(s), /^Check: skipped by l4 at /);
});

// A submodule: from the submitting checkout's clone (--reference) when it is a full one; a shallow
// clone cannot be a reference (git refuses it), so the submodule is fetched without one.
function withSubmodule(shallow, { allowInRun = true } = {}) {
  const s = setup();
  const allow = { GIT_CONFIG_COUNT: "1", GIT_CONFIG_KEY_0: "protocol.file.allow", GIT_CONFIG_VALUE_0: "always" };
  const g = (cwd, ...a) => {
    const r = spawnSync("git", ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", ...a], { cwd, encoding: "utf8", env: { ...baseEnv, ...allow } });
    assert.equal(r.status, 0, r.stderr);
    return r.stdout.trim();
  };
  const up = fixtureRoot({ "a.txt": "1" });
  g(up, "init", "-q"); g(up, "add", "-A"); g(up, "commit", "-q", "-m", "one");
  writeFileSync(join(up, "a.txt"), "2"); g(up, "commit", "-q", "-am", "two");
  g(s.root, "submodule", "add", "-q", `file://${up}`, "sub"); g(s.root, "commit", "-q", "-m", "sub");
  g(s.root, "submodule", "deinit", "-q", "-f", "sub");
  const modules = join(g(s.root, "rev-parse", "--absolute-git-dir"), "modules");
  rmSync(modules, { recursive: true, force: true });   // a fresh tree, as land's temp worktree
  const src = fixtureRoot({});
  g(src, "init", "-q");
  g(src, "clone", "-q", ...(shallow ? ["--depth", "1"] : []), `file://${up}`, "sub");
  const head = g(s.root, "rev-parse", "HEAD");
  const r = run(s, { ...(allowInRun ? allow : {}), LAND_SOURCE_TREE: src, LAND_BASE: head, LAND_HEAD: head });
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.equal(readFileSync(join(s.root, "sub", "a.txt"), "utf8"), "2");
  return existsSync(join(modules, "sub", "objects", "info", "alternates"));
}

test("a submodule borrows the submitting checkout's full clone", { skip: SKIP }, () => {
  assert.equal(withSubmodule(false), true);
});

test("a shallow clone of the submodule is not used as a reference", { skip: SKIP }, () => {
  assert.equal(withSubmodule(true), false);
});

// A host whose git config points the submodules at local mirrors (file:// URLs): git refuses that
// transport for submodules by default, and the presubmit must not (it is the submitter's own config).
test("a submodule at a file:// URL is fetched without the caller allowing file transport", { skip: SKIP }, () => {
  withSubmodule(false, { allowInRun: false });
});

// update --init can leave a submodule at its pin with its files staged as deleted, which it then
// reports as done: the presubmit resets it before land-check (scripts/land-submodules.test.mjs has the rest).
test("a submodule left with its files staged as deleted is reset before land-check", { skip: SKIP }, () => {
  const s = setup();
  const allow = { GIT_CONFIG_COUNT: "1", GIT_CONFIG_KEY_0: "protocol.file.allow", GIT_CONFIG_VALUE_0: "always" };
  const g = (cwd, ...a) => {
    const r = spawnSync("git", ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", ...a], { cwd, encoding: "utf8", env: { ...baseEnv, ...allow } });
    assert.equal(r.status, 0, r.stderr);
    return r.stdout.trim();
  };
  const up = fixtureRoot({ "a.txt": "1" });
  g(up, "init", "-q"); g(up, "add", "-A"); g(up, "commit", "-q", "-m", "one");
  g(s.root, "submodule", "add", "-q", `file://${up}`, "sub"); g(s.root, "commit", "-q", "-m", "sub");
  g(join(s.root, "sub"), "rm", "-r", "-q", "--cached", ".");
  const head = g(s.root, "rev-parse", "HEAD");
  const r = run(s, { LAND_BASE: head, LAND_HEAD: head });
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.match(r.stdout, /^land-submodules: sub: repaired: reset to the pin /m);
  assert.equal(g(join(s.root, "sub"), "status", "--porcelain"), "");
  assert.ok(existsSync(s.log), "land-check ran after the repair");
});

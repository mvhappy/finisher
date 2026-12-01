// land-presubmit-check.sh, land submit's slow phase: docs vs code, the Check: line it records, the
// skip, the host's warm target dir and its heavy lock, with a fake planner, land-check.sh and heavy.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, readFileSync, readlinkSync, realpathSync, rmSync, statSync, symlinkSync, utimesSync, writeFileSync } from "node:fs";
import { delimiter, dirname, join } from "node:path";
import { fixtureRoot } from "./gate-helpers.mjs";

// land's and the host's settings must not reach these tests, nor the host's own heavy (a fake stands in).
// This node's own dir first: a dir dropped for its heavy may be where node is.
const hostPath = [dirname(process.execPath), ...(process.env.PATH ?? "").split(delimiter).filter((d) => d && !existsSync(join(d, "heavy")))].join(delimiter);
const baseEnv = {
  ...Object.fromEntries(Object.entries(process.env).filter(([k]) => !k.startsWith("LAND_") && !k.startsWith("HEAVY_") && k !== "CARGO_TARGET_DIR" && k !== "XDG_CONFIG_HOME")),
  PATH: hostPath,
};
const SKIP = process.platform === "win32" && "bash runner";
const here = (f) => readFileSync(new URL(`./${f}`, import.meta.url), "utf8");

const PLAN = `if (process.env.FAKE_PLAN_FAIL) process.exit(2);
if (!process.argv.includes("--class")) process.exit(9);
console.log(process.env.FAKE_CLASS);
`;
const CHECK = `printf 'base=%s head=%s target=%s linked=%s max=%s held=%s fd6=%s\\n' "$LAND_BASE" "$LAND_HEAD" "$LAND_CARGO_TARGET_DIR" "$(test -L node_modules && echo yes || echo no)" "$LAND_TARGET_MAX_GB" "\${HEAVY_HELD:-}" "$( { true >&6; } 2>/dev/null && echo open || echo closed)" > "$FAKE_LOG"
echo "scope=\${LAND_CHECK_SCOPE:-unset}" >> "$FAKE_LOG"
if [ -n "\${FAKE_FAIL:-}" ]; then
  printf '{"steps":["rust tests"],"rustCrates":["fin-a"],"vitestFiles":["apps/x/a.test.ts"],"other":false}' > "$LAND_FAILURES_OUT"
  echo "land-check: FAILED"; exit 1
fi
rm -f "$LAND_FAILURES_OUT"
if [ "\${LAND_CHECK_PLAN:-0}" = 1 ]; then echo "plan only"; exit 0; fi
: > "$LAND_FAILURES_OUT"
echo "land-check: passed"
`;

function setup() {
  const root = fixtureRoot({
    "scripts/land-presubmit-check.sh": here("land-presubmit-check.sh"),
    "scripts/land-plan.mjs": PLAN,
    "scripts/land-check.sh": CHECK,
    "scripts/land-submodules.sh": here("land-submodules.sh"),
    "scripts/land-target-root.sh": here("land-target-root.sh"),
    "package.json": "{}",
  });
  const git = (...a) => spawnSync("git", ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", ...a], { cwd: root, encoding: "utf8" });
  git("init", "-q");
  git("add", "-A");
  git("commit", "-q", "-m", "x");
  const head = git("rev-parse", "HEAD").stdout.trim();
  const out = fixtureRoot({ "nm/marker": "x", "bin/heavy": HEAVY });
  chmodSync(join(out, "bin", "heavy"), 0o755);
  symlinkSync(join(out, "nm"), join(root, "node_modules"));
  return { root, head, log: join(out, "check.log"), result: join(out, "result"), home: join(out, "home"), bin: join(out, "bin"), heavyLog: join(out, "heavy.log") };
}

// The host's heavy, as far as the script can tell: it takes the lock (HEAVY_HELD) and runs the command.
const HEAVY = `#!/bin/bash
echo "heavy $* held=\${HEAVY_HELD:-}" >> "$FAKE_HEAVY_LOG"
export HEAVY_HELD=fake-$$
exec "$@"
`;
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

function run(s, env = {}, { heavy = true, os = LINUX } = {}) {
  return spawnSync(BASH, ["scripts/land-presubmit-check.sh"], {
    cwd: s.root, encoding: "utf8",
    env: {
      ...baseEnv, PATH: [os, ...(heavy ? [s.bin] : []), hostPath].join(delimiter), HOME: s.home, LAND_BASE: s.head, LAND_HEAD: s.head, LAND_BRANCH: BRANCH,
      LAND_SUBMITTER: "l4", LAND_PRESUBMIT_RESULT: s.result, FAKE_LOG: s.log, FAKE_HEAVY_LOG: s.heavyLog, FAKE_CLASS: "code", ...env,
    },
  });
}
const BRANCH = "l4/some branch";
const DIR = (root) => `${root}/presubmit-warm-v2`;
const heavyCalls = (s) => (existsSync(s.heavyLog) ? readFileSync(s.heavyLog, "utf8") : "");
const result = (s) => (existsSync(s.result) ? readFileSync(s.result, "utf8") : "");

test("a docs-only range runs no land-check and records that", { skip: SKIP }, () => {
  const s = setup();
  const r = run(s, { FAKE_CLASS: "docs" });
  assert.equal(r.status, 0, r.stderr);
  assert.match(r.stdout, /a docs-only range: no land-check/);
  assert.equal(existsSync(s.log), false);
  assert.equal(result(s), "Check: not needed: a docs-only range\n");
});

test("a code range runs land-check under heavy in the host's warm target dir, capped, with a real install, and records the green check", { skip: SKIP }, () => {
  const s = setup();
  const r = run(s, { CARGO_TARGET_DIR: "/lane/target" });
  assert.equal(r.status, 0, r.stderr);
  const dir = DIR(`${s.home}/.cache/fin-targets`);
  assert.match(readFileSync(s.log, "utf8"), new RegExp(`^base=${s.head} head=${s.head} target=${dir} linked=no max=40 held=fake-\\d+ fd6=closed\nscope=diff\n$`), "land-check runs with the presubmit's diff scope");
  assert.equal(heavyCalls(s), "heavy bash scripts/land-presubmit-check.sh held=\n");
  assert.match(r.stdout, /taking the host's heavy lock/);
  assert.equal(result(s), `Check: land-check green at ${s.head} (branch ${s.head} on ${s.head})\n`);
  assert.ok(existsSync(dir), "a green check keeps the warm dir");
  // The next branch's check, red, reuses it, and keeps it too.
  assert.equal(run(s, { FAKE_FAIL: "1", LAND_BRANCH: "l2/other" }).status, 1);
  assert.match(readFileSync(s.log, "utf8"), new RegExp(`target=${dir} `));
  assert.ok(existsSync(dir));
});

test("an inherited HEAVY_HELD still goes through heavy (it checks it); without heavy on PATH it refuses to build", { skip: SKIP }, () => {
  const s = setup();
  const r = run(s, { HEAVY_HELD: "123", LAND_PRESUBMIT_LOCKED: "1" });
  assert.equal(r.status, 0, r.stderr);
  assert.equal(heavyCalls(s), "heavy bash scripts/land-presubmit-check.sh held=123\n", "heavy judges the inherited HEAVY_HELD, once");
  rmSync(s.log);
  const n = run(s, {}, { heavy: false });
  assert.equal(n.status, 2);
  assert.match(n.stderr, /no heavy on PATH: the host's warm target dir is used only under its heavy lock/);
  assert.equal(existsSync(s.log), false, "nothing ran");
  assert.equal(result(s), "Check: land-check green at " + s.head + ` (branch ${s.head} on ${s.head})\n`, "the refusal records nothing");
  // A docs-only range builds nothing: it needs no lock.
  assert.equal(run(s, { FAKE_CLASS: "docs" }, { heavy: false }).status, 0);
});

test("LAND_PRESUBMIT_TARGET_MAX_GB is the warm dir's cap; a bad one is refused", { skip: SKIP }, () => {
  const s = setup();
  assert.equal(run(s, { LAND_PRESUBMIT_TARGET_MAX_GB: "12", LAND_TARGET_MAX_GB: "99" }).status, 0);
  assert.match(readFileSync(s.log, "utf8"), / max=12 /);
  rmSync(s.log);
  const r = run(s, { LAND_PRESUBMIT_TARGET_MAX_GB: "lots" });
  assert.equal(r.status, 2);
  assert.match(r.stderr, /LAND_PRESUBMIT_TARGET_MAX_GB=lots: use a whole number of GB/);
  assert.equal(existsSync(s.log), false);
});

test("the per-branch dirs of before go once idle for 6 hours; the warm dir and other dirs stay", { skip: SKIP }, () => {
  const s = setup();
  const root = fixtureRoot({});
  const idle = new Date(Date.now() - 7 * 3600e3);
  const old = join(root, "presubmit-gone-12345678");
  mkdirSync(old); utimesSync(old, idle, idle);
  mkdirSync(join(root, "presubmit-recent-12345678"));
  mkdirSync(join(root, "lane-l4")); utimesSync(join(root, "lane-l4"), idle, idle);
  mkdirSync(join(root, "presubmit-notes")); utimesSync(join(root, "presubmit-notes"), idle, idle);
  mkdirSync(DIR(root)); utimesSync(DIR(root), idle, idle);
  assert.equal(run(s, { FAKE_FAIL: "1", LAND_PRESUBMIT_TARGET_ROOT: root }).status, 1);
  assert.equal(existsSync(old), false);
  assert.ok(existsSync(join(root, "presubmit-recent-12345678")), "an older script's check may still build in it");
  assert.ok(existsSync(join(root, "lane-l4")));
  assert.ok(existsSync(join(root, "presubmit-notes")), "not a per-branch dir (no hash)");
  assert.ok(Date.now() - statSync(DIR(root)).mtimeMs < 3600e3, "the warm dir is touched");
});

// land makes the next temp tree before its check gets the lock: the check before may build after its
// checkout, and cargo would take those newer artifacts as fresh. With the lock held the tree is touched.
test("the tree's files are touched once the lock is held, the linked node_modules not", { skip: SKIP }, () => {
  const s = setup();
  const past = new Date(Date.now() - 86400e3);
  utimesSync(join(s.root, "package.json"), past, past);
  const marker = join(readlinkSync(join(s.root, "node_modules")), "marker");   // the link itself goes
  utimesSync(marker, past, past);
  const t0 = Date.now() - 5e3;
  assert.equal(run(s).status, 0);
  assert.ok(statSync(join(s.root, "package.json")).mtimeMs > t0);
  assert.ok(statSync(marker).mtimeMs < t0, "the submitting checkout's node_modules are not touched");
});

// land's kept tree (LAND_PRESUBMIT_TREE=persistent): no touch when it built the warm dir last and completely.
// Holds a warm dir's lock in one process (perl's flock, as on a Mac without flock(1)) until killed.
function holdLock(file) {
  const ready = `${file}.held`;
  const p = spawn("perl", ["-MFcntl=:flock", "-e", 'open(my $f, ">>", $ARGV[0]) or die; flock($f, LOCK_EX) or die; open(my $r, ">", $ARGV[1]) or die; close $r; sleep 60', file, ready], { stdio: "ignore" });
  for (let i = 0; i < 100 && !existsSync(ready); i++) spawnSync("sleep", ["0.05"]);
  return p;
}
const free = (file) => { for (let i = 0; i < 100 && spawnSync("perl", ["-MFcntl=:flock", "-e", 'open(my $f, ">>", $ARGV[0]) or exit 2; flock($f, LOCK_EX | LOCK_NB) or exit 1', file]).status !== 0; i++) spawnSync("sleep", ["0.05"]); };
const STAMP = (s) => join(DIR(`${s.home}/.cache/fin-targets`), ".land-presubmit-tree");
// wall-clock: a file time in the past for a fixture (and the moment just before a run), not a wait.
const ago = (ms) => Date.now() - ms;
const old = (s) => { const past = new Date(ago(86400e3)); utimesSync(join(s.root, "package.json"), past, past); return ago(5e3); };
const touched = (s, t0) => statSync(join(s.root, "package.json")).mtimeMs > t0;
test("the kept tree skips the touch only after its own complete build of the same warm dir", { skip: SKIP }, () => {
  const s = setup();
  const kept = { LAND_PRESUBMIT_TREE: "persistent" };
  let t0 = old(s);
  assert.equal(run(s, kept).status, 0);
  assert.ok(touched(s, t0), "no stamp yet: touched");
  assert.equal(readFileSync(STAMP(s), "utf8"), `${realpathSync(s.root)}\n`, "a green check stamps the dir with its tree");
  t0 = old(s);
  const r = run(s, kept);
  assert.equal(r.status, 0);
  assert.match(r.stdout, /land's kept tree built .* last: only the files git changed are new \(no touch\)/);
  assert.ok(!touched(s, t0), "its own last build: not touched");
  // A red check (or one killed part way) leaves no stamp: the next one touches.
  assert.equal(run(s, { ...kept, FAKE_FAIL: "1" }).status, 1);
  assert.equal(existsSync(STAMP(s)), false, "cleared at the start, not written when red");
  t0 = old(s);
  assert.equal(run(s, kept).status, 0);
  assert.ok(touched(s, t0), "after a red check: touched");
  // A temp tree's check in between clears it too, and stamps nothing.
  assert.equal(run(s).status, 0);
  assert.equal(existsSync(STAMP(s)), false);
  t0 = old(s);
  assert.equal(run(s, kept).status, 0);
  assert.ok(touched(s, t0), "after another tree's build: touched");
  // Another kept tree's stamp is not this one's.
  writeFileSync(STAMP(s), "/elsewhere/tree\n");
  t0 = old(s);
  assert.equal(run(s, kept).status, 0);
  assert.ok(touched(s, t0));
});

test("a plan-only land-check (LAND_CHECK_PLAN=1) passes but does not stamp the dir", { skip: SKIP }, () => {
  const s = setup();
  const kept = { LAND_PRESUBMIT_TREE: "persistent" };
  assert.equal(run(s, kept).status, 0);
  assert.ok(existsSync(STAMP(s)));
  assert.equal(run(s, { ...kept, LAND_CHECK_PLAN: "1" }).status, 0);
  assert.equal(existsSync(STAMP(s)), false, "cleared at the start, not stamped by a plan");
});

test("the older script's warm dir is left for the operator, and counts toward the cap", { skip: SKIP }, () => {
  const s = setup();
  const root = fixtureRoot({});
  mkdirSync(join(root, "presubmit-warm"));
  writeFileSync(join(root, "presubmit-warm", "x"), Buffer.alloc(64 * 1024, 1));   // blocks on any fs, tmpfs too
  const idle = new Date(ago(7 * 3600e3));
  utimesSync(join(root, "presubmit-warm"), idle, idle);
  assert.equal(run(s, { LAND_PRESUBMIT_TARGET_ROOT: root, LAND_PRESUBMIT_TARGET_MAX_GB: "040" }).status, 0);
  assert.ok(existsSync(join(root, "presubmit-warm", "x")), "idle for hours: still kept");
  // 040 is read as 40 (base 10), less what the old dir holds, in KiB, as whole GB.
  const k = Number(spawnSync("du", ["-sk", join(root, "presubmit-warm")], { encoding: "utf8" }).stdout.split(/\s/)[0]);
  assert.ok(k > 0);
  assert.match(readFileSync(s.log, "utf8"), new RegExp(` max=${Math.floor((40 * 1048576 - k) / 1048576)} `));
  assert.ok(existsSync(DIR(root)));
});

test("each check holds its warm dir: a second one at once takes the next, or waits for the first", { skip: SKIP }, () => {
  const s = setup();
  const root = fixtureRoot({});
  const lockFile = join(root, "presubmit-warm-v2.lock");
  const hold = holdLock(lockFile);
  try {
    // LAND_PRESUBMIT_WARM_DIRS can lower heavy's slots, never raise them.
    const r = run(s, { LAND_PRESUBMIT_TARGET_ROOT: root, HEAVY_SLOTS: "02", LAND_PRESUBMIT_WARM_DIRS: "05" });
    assert.equal(r.status, 0, r.stderr);
    assert.match(readFileSync(s.log, "utf8"), new RegExp(`target=${root}/presubmit-warm-v2-2 `));
    assert.match(readFileSync(s.log, "utf8"), / fd6=closed/, "land-check runs without the warm dir's lock");
  } finally { hold.kill(); }
  free(lockFile);
  const r = run(s, { LAND_PRESUBMIT_TARGET_ROOT: root });
  assert.equal(r.status, 0, r.stderr);
  assert.match(readFileSync(s.log, "utf8"), new RegExp(`target=${root}/presubmit-warm-v2 `), "one dir (the default): the first, once free");
  assert.equal(existsSync(join(root, "presubmit-warm-v2-3")), false, "no dir beyond the ones used");
  assert.equal(run(s, { LAND_PRESUBMIT_WARM_DIRS: "0" }).status, 2);
});

test("every warm dir in use: the check waits for the first", { skip: SKIP }, () => {
  const s = setup();
  const root = fixtureRoot({});
  const hold = holdLock(join(root, "presubmit-warm-v2.lock"));
  spawn("bash", ["-c", `sleep 1.5; kill ${hold.pid}`], { stdio: "ignore", detached: true }).unref();
  // Two slots, but LAND_PRESUBMIT_WARM_DIRS=1: the one dir, waited for.
  const r = run(s, { LAND_PRESUBMIT_TARGET_ROOT: root, HEAVY_SLOTS: "2", LAND_PRESUBMIT_WARM_DIRS: "1" });
  hold.kill();
  assert.equal(r.status, 0, r.stderr);
  assert.match(r.stdout, /every warm dir is in use: waiting for/);
  assert.match(readFileSync(s.log, "utf8"), new RegExp(`target=${root}/presubmit-warm-v2 `));
  assert.equal(existsSync(join(root, "presubmit-warm-v2-2")), false, "an extra dir is made only when used");
});

// land reads the line only in a script's leading comment block (shebang, `#` lines, blank lines).
const header = (f) => { const l = here(f).split("\n"); const n = l.findIndex((x) => !/^(#.*|\s*)$/.test(x)); return l.slice(0, n < 0 ? l.length : n).join("\n"); };
test("land runs both phases without its heavy wrapper: their land-presubmit-wrap lines", () => {
  assert.match(header("land-presubmit.sh"), /^# land-presubmit-wrap: none$/m, "the fast gates build nothing");
  assert.match(header("land-presubmit-check.sh"), /^# land-presubmit-wrap: self$/m, "the check takes heavy itself");
});

test("the check runs land's LAND_HEAVY, never another heavy on PATH; one that does not resolve is refused", { skip: SKIP }, () => {
  const s = setup();
  const own = fixtureRoot({ heavy: HEAVY.replace("FAKE_HEAVY_LOG", "OWN_HEAVY_LOG") });
  chmodSync(join(own, "heavy"), 0o755);
  const ownLog = join(own, "heavy.log");
  const r = run(s, { LAND_HEAVY: join(own, "heavy"), OWN_HEAVY_LOG: ownLog });
  assert.equal(r.status, 0, r.stderr);
  assert.equal(readFileSync(ownLog, "utf8"), "heavy bash scripts/land-presubmit-check.sh held=\n", "land's heavy took the lock");
  assert.equal(heavyCalls(s), "", "the PATH heavy never ran");
  assert.match(readFileSync(s.log, "utf8"), / held=fake-\d+ /);
  rmSync(s.log);
  // LAND_HEAVY names no executable: refused, not replaced by the PATH heavy.
  const n = run(s, { LAND_HEAVY: join(own, "missing") });
  assert.equal(n.status, 2);
  assert.match(n.stderr, /LAND_HEAVY=.*missing is not an executable heavy: the host's warm target dir is used only under its heavy lock/);
  assert.equal(heavyCalls(s), "");
  assert.equal(existsSync(s.log), false, "nothing ran");
  // Neither LAND_HEAVY nor a heavy on PATH: refused.
  const none = run(s, {}, { heavy: false });
  assert.equal(none.status, 2);
  assert.match(none.stderr, /no heavy on PATH/);
  assert.equal(existsSync(s.log), false, "nothing ran");
});

test("a range that builds nothing writes heavy's grant line itself; a code range's is heavy's", { skip: SKIP }, () => {
  const grantLine = /^granted \d+ waited 0\n$/;
  for (const [what, env, os] of [["docs only", { FAKE_CLASS: "docs" }, LINUX], ["--skip-check", { LAND_PRESUBMIT_SKIP_CHECK: "1" }, LINUX], ["not Linux", {}, unameDir("Darwin")]]) {
    const s = setup();
    const grant = join(s.home, "grant");
    mkdirSync(s.home, { recursive: true });
    const r = run(s, { ...env, HEAVY_GRANT_FILE: grant }, { os });
    assert.equal(r.status, 0, `${what}: ${r.stderr}`);
    assert.match(readFileSync(grant, "utf8"), grantLine, what);
    assert.equal(heavyCalls(s), "", `${what}: no heavy`);
  }
  const s = setup();
  const grant = join(s.home, "grant");
  mkdirSync(s.home, { recursive: true });
  assert.equal(run(s, { HEAVY_GRANT_FILE: grant }).status, 0);
  assert.equal(existsSync(grant), false, "a code range: the fake heavy writes none, the script none either");
  assert.match(heavyCalls(s), /^heavy bash scripts\/land-presubmit-check\.sh/);
  // Unset: nothing written anywhere.
  assert.equal(run(setup(), { FAKE_CLASS: "docs" }).status, 0);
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

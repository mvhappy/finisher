// land-submodules.sh, land-check's submodule step: each submodule at its pin with a clean tree,
// repaired where `git submodule update` left it wrong, a named failure where it cannot be.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fixtureRoot } from "./gate-helpers.mjs";

const SKIP = process.platform === "win32" && "bash runner";
const here = (f) => readFileSync(new URL(`./${f}`, import.meta.url), "utf8");
// No host git config (a mirror's insteadOf, a protocol.file.allow) may change what the step does.
const gitHome = fixtureRoot({ gitconfig: "" });
const baseEnv = {
  ...Object.fromEntries(Object.entries(process.env).filter(([k]) => !k.startsWith("LAND_") && !k.startsWith("GIT_"))),
  GIT_CONFIG_NOSYSTEM: "1", GIT_CONFIG_GLOBAL: join(gitHome, "gitconfig"),
};
const ALLOW = { GIT_CONFIG_COUNT: "1", GIT_CONFIG_KEY_0: "protocol.file.allow", GIT_CONFIG_VALUE_0: "always" };
// LAND_TEST_BASH: the bash to run the step with, e.g. macOS's /bin/bash 3.2.
const BASH = process.env.LAND_TEST_BASH || "bash";

function g(cwd, ...a) {
  const r = spawnSync("git", ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", ...a], { cwd, encoding: "utf8", env: { ...baseEnv, ...ALLOW } });
  assert.equal(r.status, 0, `git ${a.join(" ")}: ${r.stderr}`);
  return r.stdout.trim();
}

/** A superproject whose `sub` (a file:// submodule, two commits upstream) is pinned at the second. */
function setup() {
  const up = fixtureRoot({ "a.txt": "1", ".gitignore": "build/\n" });
  g(up, "init", "-q"); g(up, "add", "-A"); g(up, "commit", "-q", "-m", "one");
  writeFileSync(join(up, "b.txt"), "2"); g(up, "add", "-A"); g(up, "commit", "-q", "-m", "two");
  const root = fixtureRoot({ "scripts/land-submodules.sh": here("land-submodules.sh") });
  g(root, "init", "-q");
  g(root, "submodule", "add", "-q", `file://${up}`, "sub");
  g(root, "add", "-A"); g(root, "commit", "-q", "-m", "x");
  return { root, up, sub: join(root, "sub"), pin: g(up, "rev-parse", "HEAD") };
}

const run = (s, args = ["--repair"], env = {}) => spawnSync(BASH, ["scripts/land-submodules.sh", ...args], { cwd: s.root, encoding: "utf8", env: { ...baseEnv, ...env } });
const status = (s) => g(s.sub, "status", "--porcelain");
const head = (s) => g(s.sub, "rev-parse", "HEAD");

test("a clean submodule at its pin is left as it is, its ignored build output too", { skip: SKIP }, () => {
  const s = setup();
  g(s.sub, "checkout", "-q", "--detach");
  mkdirSync(join(s.sub, "build"));
  writeFileSync(join(s.sub, "build", "out.o"), "x");
  const r = run(s);
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.doesNotMatch(r.stdout + r.stderr, /repaired/);
  assert.equal(head(s), s.pin);
  assert.ok(existsSync(join(s.sub, "build", "out.o")));
});

test("a submodule at its pin with every file staged as deleted is reset, its stray files removed", { skip: SKIP }, () => {
  const s = setup();
  g(s.sub, "rm", "-r", "-q", "--cached", ".");
  writeFileSync(join(s.sub, "stray.txt"), "x");
  assert.match(status(s), /^D {2}\.gitignore$/m);
  const r = run(s);
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.match(r.stdout, /^land-submodules: sub: repaired: reset to the pin \(was: \d+ changed or untracked paths, e\.g\. D {2}\.gitignore\)$/m);
  assert.equal(status(s), "");
  assert.equal(head(s), s.pin);
  assert.equal(existsSync(join(s.sub, "stray.txt")), false);
  assert.equal(readFileSync(join(s.sub, "b.txt"), "utf8"), "2");
});

test("a submodule whose clone lacks its pin fetches it from origin and checks it out", { skip: SKIP }, () => {
  const s = setup();
  // The clone as one made before the pin existed: no object of the second commit.
  g(s.sub, "checkout", "-q", "--detach", "HEAD~1");
  for (const ref of g(s.sub, "for-each-ref", "--format=%(refname)").split("\n").filter(Boolean)) g(s.sub, "update-ref", "-d", ref);
  g(s.sub, "update-ref", "refs/heads/old", "HEAD");
  g(s.sub, "reflog", "expire", "--all", "--expire=now");
  g(s.sub, "gc", "-q", "--prune=now");
  assert.notEqual(spawnSync("git", ["cat-file", "-e", `${s.pin}^{commit}`], { cwd: s.sub }).status, 0);
  // --verify: the caller (land-presubmit-check) ran update itself, and it could not fetch the pin.
  const r = run(s, ["--verify", "--repair"]);
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.match(r.stdout, new RegExp(`^land-submodules: sub: repaired: fetched ${s.pin}; reset to the pin \\(was: HEAD is [0-9a-f]+, not the pin ${s.pin}\\)$`, "m"));
  assert.equal(head(s), s.pin);
  assert.equal(status(s), "");
});

test("a submodule not checked out at all is checked out, through a file:// URL the caller did not allow", { skip: SKIP }, () => {
  const s = setup();
  g(s.root, "submodule", "deinit", "-q", "-f", "sub");
  rmSync(join(g(s.root, "rev-parse", "--absolute-git-dir"), "modules"), { recursive: true, force: true });
  const r = run(s, ["--verify", "--repair"]);
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.match(r.stdout, /^land-submodules: sub: repaired: checked out$/m);
  assert.equal(head(s), s.pin);
  assert.equal(status(s), "");
});

test("a pin that is on no origin fails the step, naming the submodule as an infrastructure failure", { skip: SKIP }, () => {
  const s = setup();
  const gone = "0123456789abcdef0123456789abcdef01234567";
  g(s.root, "update-index", "--cacheinfo", `160000,${gone},sub`);
  g(s.root, "commit", "-q", "-m", "a pin upstream never had");
  const r = run(s);
  assert.equal(r.status, 1, r.stdout + r.stderr);
  assert.match(r.stderr, new RegExp(`^land-submodules: sub: its pin ${gone} could not be fetched from file://${s.up} \\(.+\\)$`, "m"));
  assert.match(r.stderr, /infrastructure failure .*not the branch's fault\n$/);
});

test("a pin the range itself moved and that no origin has is named as the branch's", { skip: SKIP }, () => {
  const s = setup();
  const base = g(s.root, "rev-parse", "HEAD");
  const gone = "0123456789abcdef0123456789abcdef01234567";
  g(s.root, "update-index", "--cacheinfo", `160000,${gone},sub`);
  g(s.root, "commit", "-q", "-m", "a bump to an unpushed commit");
  const r = run(s, ["--repair"], { LAND_BASE: base });
  assert.equal(r.status, 1, r.stdout + r.stderr);
  assert.match(r.stderr, /^land-submodules: sub: its pin \w+ could not be fetched .*\(this range changes the pin: is that commit pushed to the submodule's origin\?\)$/m);
  assert.doesNotMatch(r.stderr, /infrastructure failure/);
});

test("a corrupt submodule index is replaced", { skip: SKIP }, () => {
  const s = setup();
  writeFileSync(join(g(s.sub, "rev-parse", "--absolute-git-dir"), "index"), "garbage");
  const r = run(s);
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.match(r.stdout, /^land-submodules: sub: repaired: reset to the pin \(was: git status fails: .+\)$/m);
  assert.equal(status(s), "");
  assert.equal(head(s), s.pin);
});

test("a repair never moves a branch the submodule has checked out", { skip: SKIP }, () => {
  const s = setup();
  g(s.sub, "checkout", "-q", "-b", "work", "HEAD~1");
  const was = head(s);
  const r = run(s, ["--verify", "--repair"]);
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.equal(head(s), s.pin);
  assert.equal(g(s.sub, "rev-parse", "refs/heads/work"), was);
});

test("without --repair (a check by hand) a local edit and its branch stay, reported", { skip: SKIP }, () => {
  const s = setup();
  g(s.sub, "checkout", "-q", "-b", "work");
  writeFileSync(join(s.sub, "a.txt"), "mine");
  writeFileSync(join(s.sub, "new.txt"), "mine");
  const r = run(s, []);
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.match(r.stdout, /^land-submodules: sub: 2 changed or untracked paths, e\.g\. M a\.txt \(left as it is: no --repair\)$/m);
  assert.equal(readFileSync(join(s.sub, "a.txt"), "utf8"), "mine");
  assert.ok(existsSync(join(s.sub, "new.txt")));
  assert.equal(g(s.sub, "symbolic-ref", "--short", "HEAD"), "work");
});

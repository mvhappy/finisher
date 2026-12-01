import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, mkdirSync, readdirSync, rmSync, unlinkSync, utimesSync, writeFileSync, renameSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { cacheDir, cacheOff, envStamp, openCache, parseStatus, snapshot, stepKey, stepName, useCache } from "./gate-cache.mjs";
import { steps } from "./gates.mjs";

function git(root, ...args) {
  const r = spawnSync("git", args, { cwd: root, encoding: "utf8" });
  assert.equal(r.status, 0, r.stderr);
  return r.stdout.trim();
}

/** A repository with one commit on `main`, and `home/sp4c-edit-breadth` naming it (the range's default base). */
function repo(t) {
  const root = mkdtempSync(join(tmpdir(), "gate-cache-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  git(root, "init", "-q", "-b", "main");
  git(root, "config", "user.email", "t@example.invalid");
  git(root, "config", "user.name", "t");
  git(root, "config", "commit.gpgsign", "false");
  mkdirSync(join(root, "src"));
  writeFileSync(join(root, "src/a.ts"), "export const a = 1;\n");
  writeFileSync(join(root, "src/b.rs"), "fn b() {}\n");
  writeFileSync(join(root, ".gitignore"), "out/\n");
  git(root, "add", "-A");
  git(root, "commit", "-q", "-m", "test: start");
  git(root, "update-ref", "refs/remotes/home/sp4c-edit-breadth", "HEAD");
  return root;
}

const TSC = ["node", ["scripts/check-typecheck.mjs"], { alone: true, inputs: "not-rust" }];
const CHECK = ["node", ["scripts/check-file-size.mjs"], { parallel: true }];
const key = (root, step, env = {}) => {
  const s = snapshot(root);
  return stepKey(step, { files: s.files, env: envStamp(env), history: "h" });
};

test("the cache is off in CI, in the land check, for --fast and --scope, and on request", () => {
  assert.equal(cacheOff({}), null);
  assert.equal(cacheOff({ CI: "false" }), null);
  assert.equal(cacheOff({ CI: "true" }), "CI");
  assert.equal(cacheOff({ LAND_HEAD: "abc" }), "the land check");
  assert.equal(cacheOff({ FIN_GATES_CACHE: "0" }), "FIN_GATES_CACHE=0");
  assert.equal(cacheOff({}, { fast: true }), "--fast");
  assert.equal(cacheOff({}, { scope: "diff" }), "--scope");
});

test("the cache lives outside the checkout", () => {
  assert.equal(cacheDir({ FIN_GATES_CACHE_DIR: "/x" }), "/x");
  assert.equal(cacheDir({ XDG_CACHE_HOME: "/c" }), join("/c", "finisher", "gates"));
});

test("status records: untracked, changed, renamed (both paths), a conflict and a submodule's own changes", () => {
  const out = ["? new.ts", "1 .M N... 100644 100644 100644 a a src/x y.rs", "2 R. N... 100644 100644 100644 a a R100 to.ts", "from.ts", ""].join("\0");
  assert.deepEqual(parseStatus(out), {
    exact: true,
    changed: [{ path: "new.ts" }, { path: "src/x y.rs", submodule: false }, { path: "to.ts", submodule: false }, { path: "from.ts" }],
  });
  assert.deepEqual(parseStatus("1 .M SC.. 160000 160000 160000 a a third_party/x\0").changed, [{ path: "third_party/x", submodule: true }]);
  assert.equal(parseStatus("u UU N... 1 1 1 1 a a a f\0").exact, false);
  assert.equal(parseStatus("1 .M S.M. 160000 160000 160000 a a third_party/x\0").exact, false);
  assert.equal(parseStatus("1 .M S..U 160000 160000 160000 a a third_party/x\0").exact, false);
});

test("the snapshot is the disk: edits, new files and deletions count, ignored files do not", (t) => {
  const root = repo(t);
  const before = snapshot(root).files;
  assert.deepEqual([...before.keys()].sort(), [".gitignore", "src/a.ts", "src/b.rs"]);
  writeFileSync(join(root, "src/a.ts"), "export const a = 2;\n");
  writeFileSync(join(root, "src/c.ts"), "export const c = 3;\n");
  mkdirSync(join(root, "out"));
  writeFileSync(join(root, "out/built.js"), "x");
  unlinkSync(join(root, "src/b.rs"));
  const after = snapshot(root).files;
  assert.deepEqual([...after.keys()].sort(), [".gitignore", "src/a.ts", "src/c.ts"]);
  assert.equal(after.get("src/a.ts"), `100644 ${git(root, "hash-object", "src/a.ts")}`);
  assert.notEqual(after.get("src/a.ts"), before.get("src/a.ts"));
});

test("a step's key follows the files it reads: the typecheck ignores Rust, a check reads everything", (t) => {
  const root = repo(t);
  const tsc = key(root, TSC);
  const check = key(root, CHECK);
  writeFileSync(join(root, "src/b.rs"), "fn b() { let _ = 1; }\n");
  assert.equal(key(root, TSC), tsc);
  assert.notEqual(key(root, CHECK), check);
  writeFileSync(join(root, "src/a.ts"), "export const a = 2;\n");
  assert.notEqual(key(root, TSC), tsc);
  git(root, "checkout", "-q", "--", ".");
  assert.equal(key(root, TSC), tsc, "back to the committed content, back to the key");
  assert.equal(key(root, CHECK), check);
});

test("the format check reads Rust, manifests and scripts, not TypeScript", (t) => {
  const root = repo(t);
  const FMT = ["node", ["scripts/check-rust-fmt.mjs"], { inputs: "rust-fmt" }];
  const k = key(root, FMT);
  writeFileSync(join(root, "src/a.ts"), "export const a = 9;\n");
  assert.equal(key(root, FMT), k);
  for (const [path, body] of [["src/b.rs", "fn b() {}\n\n"], ["Cargo.toml", "[workspace]\n"], ["scripts/x.mjs", "1"]]) {
    mkdirSync(join(root, "scripts"), { recursive: true });
    writeFileSync(join(root, path), body);
    assert.notEqual(key(root, FMT), k, path);
  }
});

test("a rename is a change even when the content is not", (t) => {
  const root = repo(t);
  const k = key(root, TSC);
  renameSync(join(root, "src/a.ts"), join(root, "src/z.ts"));
  assert.notEqual(key(root, TSC), k);
});

test("the key reads the environment that steers a step, not the target dir or the job count", (t) => {
  const root = repo(t);
  const k = key(root, CHECK, {});
  assert.equal(key(root, CHECK, { CARGO_TARGET_DIR: "/t", FIN_GATES_JOBS: "3", HOME: "/h" }), k);
  assert.notEqual(key(root, CHECK, { FIN_SKIP_DENY: "1" }), k);
  assert.notEqual(key(root, CHECK, { RUSTFLAGS: "-Dwarnings" }), k);
  assert.notEqual(envStamp({}, "linux"), envStamp({}, "darwin"));
});

test("history counts for a step unless it declares its inputs", (t) => {
  const root = repo(t);
  const s = snapshot(root);
  const at = (step, history) => stepKey(step, { files: s.files, env: envStamp({}), history });
  assert.notEqual(at(CHECK, "a..b"), at(CHECK, "a..c"));
  assert.equal(at(TSC, "a..b"), at(TSC, "a..c"));
  assert.throws(() => at(["node", ["x"], { inputs: "nope" }], "h"), /unknown inputs "nope"/);
});

test("a passed step is green at the same state and runs again after a change it reads", (t) => {
  const root = repo(t);
  const dir = join(root, "..", `${root.split("/").pop()}-cache`);
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const env = { FIN_GATES_CACHE_DIR: dir };
  const first = openCache({ root, env, dir });
  const p1 = first.plan([TSC, CHECK]);
  assert.equal(p1.run.length, 2);
  assert.equal(first.finish(p1.run), 2);
  const p2 = openCache({ root, env, dir }).plan([TSC, CHECK]);
  assert.deepEqual(p2.green.map((g) => g.step), [TSC, CHECK]);
  writeFileSync(join(root, "src/b.rs"), "fn b() { let _ = 2; }\n");
  const p3 = openCache({ root, env, dir }).plan([TSC, CHECK]);
  assert.deepEqual(p3.green.map((g) => g.step), [TSC]);
  assert.deepEqual(p3.run.map((r) => r.step), [CHECK]);
});

test("a step is not marked green when what it reads changed while the gates ran", (t) => {
  const root = repo(t);
  const dir = mkdtempSync(join(tmpdir(), "gate-cache-dir-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const cache = openCache({ root, env: {}, dir });
  const { run } = cache.plan([TSC, CHECK]);
  writeFileSync(join(root, "src/b.rs"), "fn b() { let _ = 3; }\n");
  assert.equal(cache.finish(run), 1, "the typecheck does not read the Rust file; the check does");
  assert.deepEqual(readdirSync(dir), [run[0].key]);
});

test("a new commit on the range reruns the steps that read history", (t) => {
  const root = repo(t);
  const dir = mkdtempSync(join(tmpdir(), "gate-cache-dir-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const first = openCache({ root, env: {}, dir });
  first.finish(first.plan([TSC, CHECK]).run);
  git(root, "commit", "-q", "--allow-empty", "-m", "test: more");
  const p = openCache({ root, env: {}, dir }).plan([TSC, CHECK]);
  assert.deepEqual(p.green.map((g) => g.step), [TSC]);
});

test("entries older than the keep window are pruned", (t) => {
  const root = repo(t);
  const dir = mkdtempSync(join(tmpdir(), "gate-cache-dir-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  writeFileSync(join(dir, "old"), "");
  writeFileSync(join(dir, "new"), "");
  const now = Date.now();
  utimesSync(join(dir, "old"), new Date(now - 15 * 86400e3), new Date(now - 15 * 86400e3));
  openCache({ root, env: {}, dir, now });
  assert.deepEqual(readdirSync(dir), ["new"]);
});

test("useCache: off in CI hands back every step and marks nothing", (t) => {
  const root = repo(t);
  const dir = mkdtempSync(join(tmpdir(), "gate-cache-dir-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const c = useCache([TSC, CHECK], { fast: false }, { root, env: { CI: "true", FIN_GATES_CACHE_DIR: dir }, log: () => assert.fail("no line in CI") });
  assert.deepEqual(c.run, [TSC, CHECK]);
  assert.equal(c.note, null);
  c.passed(TSC);
  c.finish();
  assert.deepEqual(readdirSync(dir), []);
});

test("useCache: a second run skips the green steps and says so", (t) => {
  const root = repo(t);
  const dir = mkdtempSync(join(tmpdir(), "gate-cache-dir-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const env = { FIN_GATES_CACHE_DIR: dir };
  const first = useCache([TSC, CHECK], {}, { root, env, log: () => {} });
  first.passed(TSC);
  first.finish();
  const lines = [];
  const second = useCache([TSC, CHECK], {}, { root, env, log: (l) => lines.push(l) });
  assert.deepEqual(second.run, [CHECK]);
  assert.equal(second.note, "1 steps green at this state (FIN_GATES_CACHE=0 runs them)");
  assert.deepEqual(lines, ["gates: green at this state, not run: check-typecheck.mjs"]);
});

test("useCache: a conflicted tree runs every step", (t) => {
  const root = repo(t);
  git(root, "checkout", "-q", "-b", "other");
  writeFileSync(join(root, "src/a.ts"), "export const a = 'other';\n");
  git(root, "commit", "-q", "-am", "test: other");
  git(root, "checkout", "-q", "main");
  writeFileSync(join(root, "src/a.ts"), "export const a = 'main';\n");
  git(root, "commit", "-q", "-am", "test: main");
  spawnSync("git", ["merge", "-q", "other"], { cwd: root });
  const lines = [];
  const c = useCache([TSC], {}, { root, env: { FIN_GATES_CACHE_DIR: join(root, "..", "unused") }, log: (l) => lines.push(l) });
  assert.deepEqual(c.run, [TSC]);
  assert.deepEqual(lines, ["gates: the step cache is off for this run (a merge conflict)"]);
});

test("every declared input set exists; the typecheck reads no Rust, the format check no TypeScript", () => {
  const files = new Map([["a.rs", "x"]]);
  for (const step of steps) stepKey(step, { files, env: "", history: "" });
  assert.equal(steps.find(([, a]) => a[0] === "scripts/check-typecheck.mjs")[2].inputs, "not-rust");
  assert.equal(steps.find(([, a]) => a[0] === "scripts/check-rust-fmt.mjs")[2].inputs, "rust-fmt");
});

test("step names are short", () => {
  assert.equal(stepName(CHECK), "check-file-size.mjs");
  assert.equal(stepName(["cargo", ["build", "-q", "-p", "fin-core"]]), "cargo build -p fin-core");
});

import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { fixtureRoot, runGate } from "./gate-helpers.mjs";

const SCHEMA = "packages/core-types/schema/fin-core.schema.json";
const PIN = "third_party/skew-client.json";
const SEAM = { "packages/preview/dist/wasm/fin_wasm.js": ["Session"] };
const gate = (root) => runGate("./check-skew-pin.mjs", ["--root", root]);
const mainlineGate = (root) => runGate("./check-skew-pin.mjs", ["--root", root, "--mainline"]);

function git(root, ...args) {
  const r = spawnSync(
    "git",
    ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", ...args],
    { cwd: root, encoding: "utf8" },
  );
  assert.equal(r.status, 0, r.stderr);
  return r.stdout.trim();
}

function put(root, path, text) {
  mkdirSync(dirname(join(root, path)), { recursive: true });
  writeFileSync(join(root, path), text);
}

const schema = (root, v) => put(root, SCHEMA, JSON.stringify({ title: "x", "x-schemaVersion": v }, null, 2) + "\n");
const pin = (root, p) =>
  put(root, PIN, JSON.stringify({ commit: null, schemaVersion: 8, firstClientSchema: 8, seam: SEAM, ...p }, null, 2) + "\n");

function commit(root, msg) {
  git(root, "add", ".");
  git(root, "commit", "-q", "-m", msg);
  return git(root, "rev-parse", "HEAD");
}

/** A repository whose schema goes through `versions`, one commit each; returns the root and the
 * commits in order. */
function history(...versions) {
  const root = fixtureRoot({ "README.md": "x\n" });
  git(root, "init", "-q", "-b", "main");
  const commits = versions.map((v, i) => {
    schema(root, v);
    put(root, `c${i}.txt`, `${i}\n`); // so two commits at one schema still differ
    return commit(root, `c${i}`);
  });
  return { root, commits };
}

test("a null pin passes while the tree is at firstClientSchema", () => {
  const { root } = history(8);
  pin(root, {});
  const r = gate(root);
  assert.equal(r.code, 0, r.out);
});

test("a pin one step behind at a commit of that schema passes", () => {
  const { root, commits } = history(8, 9);
  pin(root, { commit: commits[0] });
  const r = gate(root);
  assert.equal(r.code, 0, r.out);
});

test("a mid-range commit at the pinned schema fails: the pin is the last commit at it", () => {
  const { root, commits } = history(8, 8, 9);
  pin(root, { commit: commits[0] });
  assert.equal(gate(root).code, 0, "off the integration branch the last-commit rule is not judged");
  const r = mainlineGate(root);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, new RegExp(`SKEW_PIN_NOT_LAST: .*${commits[1].slice(0, 12)} is`));
  pin(root, { commit: commits[1] });
  const last = mainlineGate(root);
  assert.equal(last.code, 0, last.out);
});

test("a pin merged in from a side branch is judged by the merge that follows it", () => {
  const { root } = history(8);
  git(root, "checkout", "-q", "-b", "side");
  put(root, "side.txt", "s\n");
  const side = commit(root, "side at 8");
  git(root, "checkout", "-q", "main");
  put(root, "main.txt", "m\n");
  commit(root, "main at 8");
  git(root, "merge", "-q", "--no-ff", "-m", "merge: side", "side");
  schema(root, 9);
  commit(root, "step");
  pin(root, { commit: side });
  const r = mainlineGate(root);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /SKEW_PIN_NOT_LAST: /);
  pin(root, { commit: git(root, "rev-parse", "HEAD~1") });
  const last = mainlineGate(root);
  assert.equal(last.code, 0, last.out);
});

test("a branch that merged integration at the pin and later merges the step passes", () => {
  const { root } = history(8);
  git(root, "checkout", "-q", "-b", "feat");
  put(root, "f1.txt", "f\n");
  commit(root, "f1");
  git(root, "checkout", "-q", "main");
  put(root, "c.txt", "c\n");
  const c = commit(root, "C at 8");
  git(root, "checkout", "-q", "feat");
  git(root, "merge", "-q", "--no-ff", "-m", "merge: main into feat", "main");
  put(root, "f2.txt", "f\n");
  commit(root, "f2");
  git(root, "checkout", "-q", "main");
  schema(root, 9);
  pin(root, { commit: c });
  commit(root, "S: step to 9, pin C");
  git(root, "checkout", "-q", "feat");
  git(root, "merge", "-q", "--no-ff", "-m", "merge: main into feat", "main");
  const r = gate(root);
  assert.equal(r.code, 0, r.out);
});

test("a pin inside a side branch with a later side commit at its schema fails", () => {
  const { root } = history(8);
  git(root, "checkout", "-q", "-b", "side");
  put(root, "s1.txt", "s\n");
  const s1 = commit(root, "s1 at 8");
  put(root, "s2.txt", "s\n");
  commit(root, "s2 at 8");
  git(root, "checkout", "-q", "main");
  put(root, "b.txt", "b\n");
  commit(root, "b at 8");
  git(root, "merge", "-q", "--no-ff", "-m", "merge: side", "side");
  schema(root, 9);
  commit(root, "step");
  pin(root, { commit: s1 });
  const r = mainlineGate(root);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /SKEW_PIN_NOT_LAST: /);
});

test("a bump branch's fork point is not the last commit once integration moved on", () => {
  const { root } = history(8);
  const a = git(root, "rev-parse", "HEAD");
  git(root, "checkout", "-q", "-b", "bump");
  schema(root, 9);
  commit(root, "X: step to 9");
  git(root, "checkout", "-q", "main");
  put(root, "b.txt", "b\n");
  commit(root, "B at 8");
  put(root, "c.txt", "c\n");
  const c = commit(root, "C at 8");
  git(root, "merge", "-q", "--no-ff", "-m", "merge: bump", "bump");
  pin(root, { commit: a });
  const r = mainlineGate(root);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, new RegExp(`SKEW_PIN_NOT_LAST: .*${c.slice(0, 12)} is`));
  pin(root, { commit: c });
  assert.equal(mainlineGate(root).code, 0);
});

test("a no-ff bump forked from the last commit whose first commit stays at the schema passes", () => {
  const { root } = history(8);
  put(root, "c.txt", "c\n");
  const c = commit(root, "C at 8");
  git(root, "checkout", "-q", "-b", "bump");
  put(root, "x1.txt", "x\n");
  commit(root, "X1 at 8");
  schema(root, 9);
  commit(root, "X2: step to 9");
  git(root, "checkout", "-q", "main");
  git(root, "merge", "-q", "--no-ff", "-m", "merge: bump", "bump");
  pin(root, { commit: c });
  const r = mainlineGate(root);
  assert.equal(r.code, 0, r.out);
});

test("two_steps_behind_fails", () => {
  const { root, commits } = history(8, 9, 10);
  pin(root, { commit: commits[0] });
  const r = gate(root);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /SKEW_PIN_STEP: .*schema 10.*pin.*8/);
});

test("one_step_with_null_commit_fails", () => {
  const { root } = history(8, 9);
  pin(root, {});
  const r = gate(root);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /SKEW_PIN_STEP: .*commit is null/);
});

test("equal_schema_with_commit_fails", () => {
  const { root, commits } = history(8);
  put(root, "later.txt", "l\n");
  commit(root, "later");
  pin(root, { commit: commits[0] });
  const r = gate(root);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /SKEW_PIN_STEP: .*schema 8.*one above/);
});

test("a null commit at a schema above firstClientSchema fails", () => {
  const { root } = history(9);
  pin(root, { schemaVersion: 9 });
  const r = gate(root);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /SKEW_PIN_STEP: .*firstClientSchema/);
});

test("raising the pin's own firstClientSchema is no waiver for a model bump", () => {
  const { root } = history(8, 9);
  pin(root, { schemaVersion: 9, firstClientSchema: 9 });
  const r = gate(root);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /SKEW_PIN_INVALID: .*firstClientSchema must be 8/);
});

test("non_ancestor_fails", () => {
  const { root } = history(8);
  git(root, "checkout", "-q", "-b", "side");
  put(root, "side.txt", "s\n");
  const side = commit(root, "side");
  git(root, "checkout", "-q", "main");
  schema(root, 9);
  commit(root, "step");
  pin(root, { commit: side });
  const r = gate(root);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /SKEW_PIN_NOT_ANCESTOR: .*not an ancestor of HEAD/);
});

test("an unknown commit fails", () => {
  const { root } = history(8, 9);
  pin(root, { commit: "0123456789abcdef0123456789abcdef01234567" });
  const r = gate(root);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /SKEW_PIN_NOT_ANCESTOR: .*not a commit/);
});

test("schema_at_commit_mismatch_fails", () => {
  const { root, commits } = history(7, 9);
  pin(root, { commit: commits[0] });
  const r = gate(root);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /SKEW_PIN_SCHEMA_AT_COMMIT: .*says 7.*pin says 8/);
});

test("shallow_history_is_refused_not_passed", () => {
  const { root: origin, commits } = history(8, 9);
  pin(origin, { commit: commits[0] });
  commit(origin, "pin");
  const dir = fixtureRoot({});
  const r0 = spawnSync("git", ["clone", "-q", "--depth", "1", `file://${origin}`, join(dir, "c")], { encoding: "utf8" });
  assert.equal(r0.status, 0, r0.stderr);
  const r = gate(join(dir, "c"));
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /SKEW_PIN_HISTORY_UNAVAILABLE: .*shallow/);
});

test("a hook's GIT_DIR / GIT_INDEX_FILE do not redirect the gate's git calls", () => {
  const { root, commits } = history(8, 9);
  pin(root, { commit: commits[0] });
  const { root: other } = history(8);
  const r = spawnSync(process.execPath, [fileURLToPath(new URL("./check-skew-pin.mjs", import.meta.url)), "--root", root], {
    encoding: "utf8",
    env: { ...process.env, GIT_DIR: join(other, ".git"), GIT_INDEX_FILE: join(other, ".git/index"), GIT_WORK_TREE: other },
  });
  assert.equal(r.status, 0, r.stdout + r.stderr);
});

test("a malformed pin fails", () => {
  const { root } = history(8);
  for (const bad of [{ commit: "main" }, { schemaVersion: "8" }, { seam: {} }, { seam: { "../x.js": ["A"] } }]) {
    pin(root, bad);
    const r = gate(root);
    assert.equal(r.code, 1, `${JSON.stringify(bad)}: ${r.out}`);
    assert.match(r.out, /SKEW_PIN_INVALID: /);
  }
});

test("a pin at schema 10 or later must name the tolerant read in the seam", () => {
  const { root, commits } = history(8, 9, 10, 11);
  pin(root, { commit: commits[2], schemaVersion: 10 });
  const r = gate(root);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /SKEW_PIN_INVALID: .*Session\.writable/);
  // Another file listing it does not count.
  pin(root, { commit: commits[2], schemaVersion: 10, seam: { ...SEAM, "packages/preview/dist/session/snapshot.js": ["Session.writable"] } });
  assert.match(gate(root).out, /SKEW_PIN_INVALID: .*Session\.writable/);
  pin(root, { commit: commits[2], schemaVersion: 10, seam: { "packages/preview/dist/wasm/fin_wasm.js": ["Session", "Session.writable"] } });
  const ok = gate(root);
  assert.equal(ok.code, 0, ok.out);
});

test("a pin below schema 10 needs no tolerant read", () => {
  const { root, commits } = history(8, 9, 10);
  pin(root, { commit: commits[1], schemaVersion: 9 });
  const r = gate(root);
  assert.equal(r.code, 0, r.out);
});

test("a missing pin fails", () => {
  const { root } = history(8);
  const r = gate(root);
  assert.equal(r.code, 1, r.out);
  assert.match(r.out, /SKEW_PIN_INVALID: .*skew-client\.json/);
});

test("the committed pin passes", () => {
  const r = gate(resolve(dirname(fileURLToPath(import.meta.url)), ".."));
  assert.equal(r.code, 0, r.out);
});

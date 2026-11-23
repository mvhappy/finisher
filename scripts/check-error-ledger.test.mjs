// `check-error-ledger.mjs` (arch D51, #323): against the merge base, no error code changes class
// or goes, and no code becomes untyped, unless `scripts/error-ledger-breaks.json` lists it.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { compare, parseBreaks } from "./check-error-ledger.mjs";
import { fixtureRoot, runGate } from "./gate-helpers.mjs";

const classes = (...rows) => rows.map((r) => `${r}\n`).join("");
const base = { classes: classes("CONFLICT\tconflict", "SCOPE_DENIED\tdenied"), untyped: "CONFLICT\nSCOPE_DENIED\n" };
const codes = (findings) => findings.map((f) => f.split(":")[0]);

test("an unchanged ledger, an appended code and a code typed since pass", () => {
  assert.deepEqual(compare(base, base, []), []);
  const grown = { classes: classes("CONFLICT\tconflict", "NEW_CODE\tvalidation", "SCOPE_DENIED\tdenied"), untyped: "SCOPE_DENIED\n" };
  assert.deepEqual(compare(base, grown, []), []);
});

test("a class edited in both files is ERROR_CLASS_CHANGED", () => {
  const head = { ...base, classes: classes("CONFLICT\tunavailable", "SCOPE_DENIED\tdenied") };
  assert.deepEqual(codes(compare(base, head, [])), ["ERROR_CLASS_CHANGED"]);
  assert.match(compare(base, head, [])[0], /CONFLICT.*conflict.*unavailable/);
});

test("an old code deleted from both files is ERROR_CODE_REMOVED; so is a deleted ledger", () => {
  const head = { classes: classes("CONFLICT\tconflict"), untyped: "CONFLICT\n" };
  assert.deepEqual(codes(compare(base, head, [])), ["ERROR_CODE_REMOVED"]);
  assert.deepEqual(codes(compare(base, { classes: undefined, untyped: undefined }, [])), ["ERROR_CODE_REMOVED", "ERROR_CODE_REMOVED"]);
});

test("a newly Open code is ERROR_NEWLY_UNTYPED; a base without untyped.txt allows any content", () => {
  const head = { classes: classes("CONFLICT\tconflict", "NEW_CODE\tvalidation", "SCOPE_DENIED\tdenied"), untyped: "CONFLICT\nNEW_CODE\nSCOPE_DENIED\n" };
  assert.deepEqual(codes(compare(base, head, [])), ["ERROR_NEWLY_UNTYPED"]);
  assert.deepEqual(compare({ ...base, untyped: undefined }, head, []), []);
  assert.deepEqual(compare({ classes: undefined, untyped: undefined }, head, []), []);
});

test("a listed break allows exactly the change it names", () => {
  const head = { classes: classes("CONFLICT\tunavailable"), untyped: "CONFLICT\nSCOPE_DENIED\n" };
  const breaks = [
    { code: "CONFLICT", from: "conflict", to: "unavailable", issue: "#999" },
    { code: "SCOPE_DENIED", from: "denied", to: "removed", issue: "#999" },
  ];
  assert.deepEqual(compare(base, head, breaks), []);
  const wrong = [{ code: "CONFLICT", from: "conflict", to: "internal", issue: "#999" }];
  assert.deepEqual(codes(compare(base, head, wrong)), ["ERROR_CLASS_CHANGED", "ERROR_CODE_REMOVED"]);
  const typedBefore = { classes: classes("CONFLICT\tconflict", "SCOPE_DENIED\tdenied"), untyped: "SCOPE_DENIED\n" };
  assert.deepEqual(codes(compare(typedBefore, base, [])), ["ERROR_NEWLY_UNTYPED"]);
  assert.deepEqual(compare(typedBefore, base, [{ code: "CONFLICT", from: "typed", to: "untyped", issue: "#999" }]), []);
});

test("a malformed breaks file throws", () => {
  assert.deepEqual(parseBreaks('{"breaks": []}'), []);
  assert.throws(() => parseBreaks("{}"), /breaks/);
  assert.throws(() => parseBreaks('{"breaks": [{"code": "CONFLICT", "from": "conflict", "to": "unavailable"}]}'), /issue/);
  assert.throws(() => parseBreaks('{"breaks": [{"code": "CONFLICT", "from": "conflict", "to": "sometimes", "issue": "#1"}]}'), /to/);
});

const LEDGER = "crates/fin-errors/tests/data/classes.txt";
const git = (root, ...args) => {
  const r = spawnSync("git", ["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false", ...args], { cwd: root, encoding: "utf8" });
  assert.equal(r.status, 0, r.stderr);
  return r.stdout.trim();
};

test("the gate reads the ledger at the merge base and at the head", () => {
  const root = fixtureRoot({ [LEDGER]: base.classes, "crates/fin-errors/tests/data/untyped.txt": base.untyped, "scripts/error-ledger-breaks.json": '{"breaks": []}\n' });
  git(root, "init", "-q");
  git(root, "add", "-A");
  git(root, "commit", "-q", "-m", "test: base");
  const sha = git(root, "rev-parse", "HEAD");
  const env = { ...process.env, FIN_GATE_BASE: sha, FIN_GATE_HEAD: "" };
  const run = () => spawnSync(process.execPath, [join(import.meta.dirname, "check-error-ledger.mjs"), "--root", root], { encoding: "utf8", env });
  assert.equal(run().status, 0, run().stderr);
  writeFileSync(join(root, LEDGER), classes("CONFLICT\tinternal", "SCOPE_DENIED\tdenied"));
  git(root, "commit", "-q", "-am", "test: head");
  const r = run();
  assert.equal(r.status, 1);
  assert.match(r.stderr, /ERROR_CLASS_CHANGED: CONFLICT/);
  assert.equal(runGate("./check-error-ledger.mjs", ["--root", fixtureRoot({})]).code, 1, "outside git it fails loudly");
});

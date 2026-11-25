// `check-error-ledger.mjs` (arch D51, #323): against the merge base, no error code changes class
// or goes, and no code becomes untyped, unless `scripts/error-ledger-breaks.json` lists it.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { compare, parseBreaks, uncatalogued } from "./check-error-ledger.mjs";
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
  const head = { classes: classes("CONFLICT\tunavailable", "SCOPE_DENIED\tdenied"), untyped: "CONFLICT\nSCOPE_DENIED\n" };
  const breaks = [{ code: "CONFLICT", from: "conflict", to: "unavailable", issue: "#999" }];
  assert.deepEqual(compare(base, head, breaks), []);
  const wrong = [{ code: "CONFLICT", from: "conflict", to: "internal", issue: "#999" }];
  assert.deepEqual(codes(compare(base, head, wrong)), ["ERROR_CLASS_CHANGED"]);
  const typedBefore = { classes: classes("CONFLICT\tconflict", "SCOPE_DENIED\tdenied"), untyped: "SCOPE_DENIED\n" };
  assert.deepEqual(codes(compare(typedBefore, base, [])), ["ERROR_NEWLY_UNTYPED"]);
  assert.deepEqual(compare(typedBefore, base, [{ code: "CONFLICT", from: "typed", to: "untyped", issue: "#999" }]), []);
});

test("a removed code is ERROR_CODE_REMOVED whatever the breaks file lists: it stays as a retired row", () => {
  const head = { classes: classes("CONFLICT\tconflict"), untyped: "CONFLICT\n" };
  const listed = [
    { code: "SCOPE_DENIED", from: "denied", to: "removed", issue: "#999" },
    { code: "SCOPE_DENIED", from: "denied", to: "conflict", issue: "#999" },
  ];
  assert.deepEqual(codes(compare(base, head, listed)), ["ERROR_CODE_REMOVED"]);
  assert.throws(() => parseBreaks('{"breaks": [{"code": "SCOPE_DENIED", "from": "denied", "to": "removed", "issue": "#1"}]}'), /ERROR_LEDGER_BREAKS_INVALID.*to/);
});

test("a typed-to-untyped break excuses only a code of the base ledger, never a brand-new code", () => {
  const head = { classes: classes("CONFLICT\tconflict", "NEW_CODE\tvalidation", "SCOPE_DENIED\tdenied"), untyped: "CONFLICT\nNEW_CODE\nSCOPE_DENIED\n" };
  const breaks = [{ code: "NEW_CODE", from: "typed", to: "untyped", issue: "#999" }];
  assert.deepEqual(codes(compare(base, head, breaks)), ["ERROR_NEWLY_UNTYPED"]);
  assert.match(compare(base, head, breaks)[0], /NEW_CODE/);
});

test("an uncatalogued-to-untyped break admits a code the base raised but did not list", () => {
  const head = { classes: classes("CONFLICT\tconflict", "OLD_RAISED\tinternal", "SCOPE_DENIED\tdenied"), untyped: "CONFLICT\nOLD_RAISED\nSCOPE_DENIED\n" };
  const breaks = [{ code: "OLD_RAISED", from: "uncatalogued", to: "untyped", issue: "#323" }];
  assert.deepEqual(compare({ ...base, raised: new Set(["OLD_RAISED"]) }, head, breaks), [], "honoured");
  assert.deepEqual(codes(compare({ ...base, raised: new Set() }, head, breaks)), ["ERROR_NEWLY_UNTYPED"], "refused: no base source holds it");
  assert.match(compare({ ...base, raised: new Set() }, head, breaks)[0], /OLD_RAISED.*no base source/);
  assert.deepEqual(codes(compare(base, head, breaks)), ["ERROR_NEWLY_UNTYPED"], "refused: nothing was asked of the base sources");
  assert.deepEqual(codes(compare({ ...base, raised: new Set(["OLD_RAISED"]) }, head, [])), ["ERROR_NEWLY_UNTYPED"], "refused: no entry");
});

test("an uncatalogued-to-untyped break is refused for a code the base ledger already has", () => {
  const typedBefore = { classes: classes("CONFLICT\tconflict", "SCOPE_DENIED\tdenied"), untyped: "SCOPE_DENIED\n", raised: new Set(["CONFLICT"]) };
  const breaks = [{ code: "CONFLICT", from: "uncatalogued", to: "untyped", issue: "#323" }];
  assert.deepEqual(codes(compare(typedBefore, base, breaks)), ["ERROR_NEWLY_UNTYPED"]);
  assert.match(compare(typedBefore, base, breaks)[0], /CONFLICT.*already has it/);
  assert.deepEqual(uncatalogued(breaks), ["CONFLICT"]);
  assert.throws(() => parseBreaks('{"breaks": [{"code": "X", "from": "uncatalogued", "to": "internal", "issue": "#1"}]}'), /ERROR_LEDGER_BREAKS_INVALID.*to/);
});

test("a code on two head ledger lines is ERROR_LEDGER_DUPLICATE, in either order and as an identical line", () => {
  for (const rows of [
    ["CONFLICT\tinternal", "CONFLICT\tconflict", "SCOPE_DENIED\tdenied"],
    ["CONFLICT\tconflict", "CONFLICT\tinternal", "SCOPE_DENIED\tdenied"],
    ["CONFLICT\tconflict", "CONFLICT\tconflict", "SCOPE_DENIED\tdenied"],
  ]) {
    assert.deepEqual(codes(compare(base, { ...base, classes: classes(...rows) }, [])), ["ERROR_LEDGER_DUPLICATE"], rows.join(" "));
  }
  const fresh = { ...base, classes: classes("CONFLICT\tconflict", "NEW_CODE\tvalidation", "NEW_CODE\tusage", "SCOPE_DENIED\tdenied") };
  assert.deepEqual(codes(compare(base, fresh, [])), ["ERROR_LEDGER_DUPLICATE"]);
});

test("a malformed breaks file throws ERROR_LEDGER_BREAKS_INVALID", () => {
  assert.deepEqual(parseBreaks('{"breaks": []}'), []);
  const invalid = (text, re) => assert.throws(() => parseBreaks(text), (e) => /^ERROR_LEDGER_BREAKS_INVALID: /.test(e.message) && re.test(e.message), text);
  invalid("{", /JSON/);
  invalid("null", /breaks/);
  invalid("{}", /breaks/);
  invalid('{"breaks": [null]}', /code/);
  invalid('{"breaks": [{"code": "CONFLICT", "from": "conflict", "to": "unavailable"}]}', /issue/);
  invalid('{"breaks": [{"code": "CONFLICT", "from": "conflict", "to": "sometimes", "issue": "#1"}]}', /to/);
  invalid('{"breaks": [{"code": "CONFLICT", "from": "untyped", "to": "typed", "issue": "#1"}]}', /from/);
  for (const code of ["conflict", "9CONFLICT", "CONF-LICT", " CONFLICT", "CONFLICT\n"]) {
    invalid(JSON.stringify({ breaks: [{ code, from: "conflict", to: "internal", issue: "#1" }] }), /code/);
  }
  const entry = { code: "CONFLICT", from: "conflict", to: "internal", issue: "#1" };
  invalid(JSON.stringify({ breaks: [entry, { ...entry, issue: "#2" }] }), /duplicate/);
  assert.equal(parseBreaks(JSON.stringify({ breaks: [entry, { ...entry, to: "unavailable" }] })).length, 2);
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

test("the gate reports a malformed breaks file as ERROR_LEDGER_BREAKS_INVALID, without a stack trace", () => {
  const root = fixtureRoot({ [LEDGER]: base.classes, "crates/fin-errors/tests/data/untyped.txt": base.untyped, "scripts/error-ledger-breaks.json": '{"breaks": [{"code": "CONFLICT"}]}\n' });
  git(root, "init", "-q");
  git(root, "add", "-A");
  git(root, "commit", "-q", "-m", "test: base");
  const env = { ...process.env, FIN_GATE_BASE: git(root, "rev-parse", "HEAD"), FIN_GATE_HEAD: "" };
  const r = spawnSync(process.execPath, [join(import.meta.dirname, "check-error-ledger.mjs"), "--root", root], { encoding: "utf8", env });
  assert.equal(r.status, 1);
  assert.match(r.stderr, /^ERROR_LEDGER_BREAKS_INVALID: scripts\/error-ledger-breaks\.json breaks\[0\]: "from"/);
  assert.doesNotMatch(r.stderr, /\n\s+at /);
});

test("the gate greps the merge base for an uncatalogued code's literal", () => {
  const UNTYPED = "crates/fin-errors/tests/data/untyped.txt";
  const BREAKS = "scripts/error-ledger-breaks.json";
  const root = fixtureRoot({ [LEDGER]: base.classes, [UNTYPED]: base.untyped, [BREAKS]: '{"breaks": []}\n', "apps/server/src/raise.ts": 'throw finError("OLD_RAISED", "x");\n', "docs/notes.md": '"DOCS_ONLY"\n', "apps/server/test/x.test.ts": '"TEST_ONLY"\n', "crates/c/tests/t.rs": '"RS_TEST_ONLY"\n' });
  git(root, "init", "-q");
  git(root, "add", "-A");
  git(root, "commit", "-q", "-m", "test: base");
  const env = { ...process.env, FIN_GATE_BASE: git(root, "rev-parse", "HEAD"), FIN_GATE_HEAD: "" };
  const run = () => spawnSync(process.execPath, [join(import.meta.dirname, "check-error-ledger.mjs"), "--root", root], { encoding: "utf8", env });
  const admit = (code) => {
    writeFileSync(join(root, LEDGER), classes("CONFLICT\tconflict", `${code}\tinternal`, "SCOPE_DENIED\tdenied"));
    writeFileSync(join(root, UNTYPED), `CONFLICT\n${code}\nSCOPE_DENIED\n`);
    writeFileSync(join(root, BREAKS), JSON.stringify({ breaks: [{ code, from: "uncatalogued", to: "untyped", issue: "#323" }] }));
    git(root, "commit", "-q", "-am", `test: admit ${code}`);
    return run();
  };
  const ok = admit("OLD_RAISED");
  assert.equal(ok.status, 0, ok.stderr);
  git(root, "reset", "-q", "--hard", "HEAD~1");
  for (const code of ["INVENTED", "DOCS_ONLY", "TEST_ONLY", "RS_TEST_ONLY"]) {
    const r = admit(code);
    assert.equal(r.status, 1, code);
    assert.match(r.stderr, new RegExp(`ERROR_NEWLY_UNTYPED: ${code} .*no base source`));
    git(root, "reset", "-q", "--hard", "HEAD~1");
  }
});

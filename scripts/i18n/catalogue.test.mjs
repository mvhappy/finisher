// check-i18n.mjs, the catalogue files and the error ledger. The source rules are
// scripts/check-i18n.test.mjs.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { violations } from "../check-i18n.mjs";
import { runGate } from "../gate-helpers.mjs";
import { entry, json, MESSAGES, tree } from "./fixture.mjs";

const DIR = "packages/i18n/messages";
/** The gate's findings for a tree (not the closing lines that say what to do instead), without the catalogue directory. */
const findings = (files, options) =>
  violations(tree(files, options))
    .filter((line) => !/^I18N_[A-Z_]+: /.test(line))
    .map((line) => (line.startsWith(`${DIR}/`) ? line.slice(DIR.length + 1) : line));
/** A translation file's text from its messages. */
const translation = (messages) => json(Object.fromEntries(Object.entries(messages).map(([key, message]) => [key, { message }])));

// --- translation files

test("a translation with some of the source's keys, each with the source's arguments, passes", () => {
  const pt = translation({ "export.title": "Exportar", "clips.moved": "{who} moveu {count, number} para {track}" });
  assert.deepEqual(findings({ [`${DIR}/pt-BR.json`]: pt, [`${DIR}/zh-Hant.json`]: translation({}) }), []);
});

test("a file under messages/ that is not named after a language is refused", () => {
  const files = { [`${DIR}/readme.json`]: translation({}), [`${DIR}/pt_BR.json`]: translation({}), [`${DIR}/notes.md`]: "x\n", [`${DIR}/pt/core.json`]: translation({}) };
  assert.deepEqual(findings(files), [
    'notes.md: I18N_BAD_LOCALE: not a catalogue: a translation is <language tag>.json',
    'pt: I18N_BAD_LOCALE: a translation is one file, pt.json; only the source language is a directory',
    'pt_BR.json: I18N_BAD_LOCALE: "pt_BR" is not a language tag',
    'readme.json: I18N_BAD_LOCALE: "readme" is not a language tag',
  ]);
});

test("a second file for one language, the source language's included, is refused", () => {
  assert.deepEqual(findings({ [`${DIR}/he.json`]: translation({}), [`${DIR}/iw.json`]: translation({}), [`${DIR}/en.json`]: translation({}) }), [
    "en.json: I18N_BAD_LOCALE: en is the source language, which is the directory en/",
    "iw.json: I18N_BAD_LOCALE: a second file for he (he.json)",
  ]);
});

test("a translated message that does not parse is refused, at its line", () => {
  const out = findings({ [`${DIR}/pt.json`]: translation({ "export.title": "Exportar", "clips.count": "{count, plural, one {# clipe}" }) });
  assert.equal(out.length, 1);
  assert.match(out[0], /^pt\.json:5: I18N_BAD_MESSAGE: "clips\.count" is not an ICU message: /);
});

test("a translated key the source language does not have is refused", () => {
  assert.deepEqual(findings({ [`${DIR}/pt.json`]: translation({ "export.titel": "Exportar" }) }), ['pt.json:2: I18N_UNKNOWN_KEY: "export.titel" is not a key of the source language']);
});

test("a translation whose arguments differ from the source message's is refused: a name missing, a name added, a narrower kind", () => {
  const pt = translation({ "clips.moved": "{who} moveu {count, number}", "export.title": "Exportar {format}", "clips.count": "{count, select, one {um} other {muitos}}" });
  assert.deepEqual(findings({ [`${DIR}/pt.json`]: pt }), [
    'pt.json:2: I18N_ARGUMENTS: "clips.moved" takes { count: number, track: text, who: text } in the source language, here { count: number, who: text }',
    'pt.json:5: I18N_ARGUMENTS: "export.title" takes none in the source language, here { format: text }',
    'pt.json:8: I18N_ARGUMENTS: "clips.count" takes { count: number } in the source language, here { count: select }',
  ]);
});

test("a translation may show a number as plain text: a language without plural forms writes {count}", () => {
  assert.deepEqual(findings({ [`${DIR}/ja.json`]: translation({ "clips.count": "{count} クリップ" }) }), []);
});

test("a translation's entry without a message, and a file that is not JSON, are refused", () => {
  const out = findings({ [`${DIR}/pt.json`]: json({ "export.title": { description: "x" } }), [`${DIR}/fr.json`]: "{ nope\n" });
  assert.equal(out.length, 2);
  assert.match(out[0], /^fr\.json: I18N_BAD_CATALOGUE: not JSON: /);
  assert.equal(out[1], 'pt.json:2: I18N_BAD_CATALOGUE: "export.title" has no message');
});

// --- the source language

test("a source key without a description is refused", () => {
  const messages = { ...MESSAGES, "export.done": { message: "Done" }, "export.failed": entry("Failed", "  ") };
  assert.deepEqual(findings({}, { messages }), [
    'en/core.json:14: I18N_NO_DESCRIPTION: "export.done" has no description for translators',
    'en/core.json:17: I18N_NO_DESCRIPTION: "export.failed" has no description for translators',
  ]);
});

test("a source message that does not parse is refused, at its line", () => {
  const out = findings({}, { messages: { "export.title": entry("Export {format"), "clips.count": MESSAGES["clips.count"] } });
  assert.equal(out.length, 1);
  assert.match(out[0], /^en\/core\.json:2: I18N_BAD_MESSAGE: "export\.title" is not an ICU message: /);
});

test("a key in two area files stops the gate there, said in the package's own words", () => {
  assert.deepEqual(findings({ [`${DIR}/en/export.json`]: json({ "export.title": entry("Export it") }) }), [
    'en: I18N_BAD_CATALOGUE: I18N_DUPLICATE_KEY "export.title": messages/en/core.json and messages/en/export.json',
  ]);
});

// --- the error ledger

const WORDS = { "error.JOB_FAILED.message": entry("The job failed."), "error.JOB_FAILED.fix": entry("Run it again.") };
const ERRORS = "packages/contracts/errors.json";
const LEDGER = "scripts/i18n-error-ledger.json";

test("an error code with its words, and one the ledger names, pass", () => {
  assert.deepEqual(findings({}, { messages: { ...MESSAGES, ...WORDS }, codes: ["JOB_FAILED", "JOB_LOST"], ledger: ["JOB_LOST"] }), []);
});

test("an error code that neither the catalogue nor the ledger names is refused, at the ledger's line it goes after", () => {
  assert.deepEqual(findings({}, { codes: ["AUTH_DENIED", "JOB_FAILED", "JOB_LOST", "ZIP_BAD", "ZIP_WORSE"], ledger: ["JOB_FAILED", "ZIP_BAD"] }), [
    `${LEDGER}:2: I18N_ERROR_UNWORDED: AUTH_DENIED has no words for a person: add "AUTH_DENIED" to "codes" after this line, before "JOB_FAILED"`,
    `${LEDGER}:3: I18N_ERROR_UNWORDED: JOB_LOST has no words for a person: add "JOB_LOST" to "codes" after this line, "JOB_FAILED"`,
    `${LEDGER}:4: I18N_ERROR_UNWORDED: ZIP_WORSE has no words for a person: add "ZIP_WORSE" to "codes" after this line, "ZIP_BAD"`,
  ]);
});

test("the closing line of an unworded code names the other way out: its words", () => {
  const gate = runGate("./check-i18n.mjs", ["--root", tree({}, { codes: ["JOB_LOST"], ledger: [] })]);
  assert.equal(gate.code, 1);
  assert.equal(
    gate.out,
    [
      `${LEDGER}:2: I18N_ERROR_UNWORDED: JOB_LOST has no words for a person: add "JOB_LOST" to "codes" on this line`,
      `I18N_ERROR_UNWORDED: a new error code goes into ${LEDGER} in the commit that adds it to ${ERRORS} (the codes are sorted, one a line; \`node scripts/check-i18n.mjs --write-ledger\` writes the file).` +
        ' The task that shows the code writes "error.<CODE>.message" and "error.<CODE>.fix" in packages/i18n/messages/en/errors-<feature>.json and deletes the ledger line.',
      "",
    ].join("\n"),
  );
});

test("a code the ledger names and the catalogue words is refused: the ledger line goes", () => {
  assert.deepEqual(findings({}, { messages: { ...MESSAGES, ...WORDS }, codes: ["JOB_FAILED", "JOB_LOST"], ledger: ["JOB_FAILED", "JOB_LOST"] }), [
    `${LEDGER}:3: I18N_ERROR_LEDGER: JOB_FAILED has its words in the catalogue: delete this line`,
  ]);
});

test("the ledger names only codes of the error list, sorted, each once", () => {
  assert.deepEqual(findings({}, { codes: ["A_ONE", "B_TWO"], ledger: ["B_TWO", "A_ONE", "C_GONE"] }), [
    `${LEDGER}:4: I18N_ERROR_LEDGER: "A_ONE" is out of order: the codes are sorted and each is named once`,
    `${LEDGER}:5: I18N_ERROR_LEDGER: C_GONE is not a code of ${ERRORS}: delete this line`,
  ]);
});

test("a code's words are a message and a fix, and name a code of the error list", () => {
  const messages = { ...MESSAGES, "error.JOB_FAILED.message": WORDS["error.JOB_FAILED.message"], "error.JOB_GONE.message": entry("Gone."), "error.JOB_GONE.fix": entry("Nothing to do.") };
  assert.deepEqual(findings({}, { messages, codes: ["JOB_FAILED"], ledger: [] }), [
    'en/core.json:14: I18N_ERROR_KEY: "error.JOB_FAILED.message" has no "error.JOB_FAILED.fix" beside it',
    `en/core.json:18: I18N_ERROR_KEY: "error.JOB_GONE.message" names no code of ${ERRORS}`,
    `en/core.json:22: I18N_ERROR_KEY: "error.JOB_GONE.fix" names no code of ${ERRORS}`,
  ]);
});

test("a code's words are shown by its code while running, so no source has to name their keys", () => {
  assert.deepEqual(findings({}, { messages: { ...MESSAGES, ...WORDS }, codes: ["JOB_FAILED"], uses: Object.keys(MESSAGES) }), []);
});

test("a reason's words are looked up by the code too, so no source has to name their keys", () => {
  const messages = { ...MESSAGES, ...WORDS, "error.JOB_FAILED.reason.too_long": entry("It is too long."), "error.JOB_FAILED.reason.softwareOnly": entry("No hardware encoder.") };
  assert.deepEqual(findings({}, { messages, codes: ["JOB_FAILED"], uses: Object.keys(MESSAGES) }), []);
});

test("a reason alone does not word a code: its ledger line stays, and without one the code is unworded", () => {
  const messages = { ...MESSAGES, "error.JOB_LOST.reason.gone": entry("It is gone.") };
  assert.deepEqual(findings({}, { messages, codes: ["JOB_LOST"], ledger: ["JOB_LOST"] }), []);
  assert.deepEqual(findings({}, { messages, codes: ["JOB_LOST"], ledger: [] }), [`${LEDGER}:2: I18N_ERROR_UNWORDED: JOB_LOST has no words for a person: add "JOB_LOST" to "codes" on this line`]);
});

test("a reason's key names a code of the error list", () => {
  const messages = { ...MESSAGES, "error.JOB_GONE.reason.late": entry("Late.") };
  assert.deepEqual(findings({}, { messages, codes: ["JOB_FAILED"], ledger: ["JOB_FAILED"] }), [`en/core.json:14: I18N_ERROR_KEY: "error.JOB_GONE.reason.late" names no code of ${ERRORS}`]);
});

test("without a ledger file every code needs its words, and the gate says only that", () => {
  assert.deepEqual(findings({}, { messages: { ...MESSAGES, ...WORDS }, codes: ["JOB_FAILED"] }), []);
  assert.deepEqual(findings({}, { codes: ["AUTH_DENIED", "JOB_FAILED"], messages: { ...MESSAGES, "error.AUTH_DENIED.message": entry("No."), "error.AUTH_DENIED.fix": entry("Sign in.") } }), [
    `${ERRORS}:10: I18N_ERROR_UNWORDED: JOB_FAILED has no words for a person: write "error.JOB_FAILED.message" and "error.JOB_FAILED.fix" in packages/i18n/messages/en/errors-<feature>.json`,
  ]);
});

test("--write-ledger writes the codes without words, sorted, one a line", () => {
  const root = tree({}, { messages: { ...MESSAGES, ...WORDS }, codes: ["ZIP_BAD", "JOB_FAILED", "AUTH_DENIED"], ledger: ["STALE"] });
  assert.deepEqual(runGate("./check-i18n.mjs", ["--root", root, "--write-ledger"]), { code: 0, out: "" });
  assert.equal(readFileSync(join(root, LEDGER), "utf8"), '{\n  "codes": [\n    "AUTH_DENIED",\n    "ZIP_BAD"\n  ]\n}\n');
  assert.deepEqual(runGate("./check-i18n.mjs", ["--root", root]), { code: 0, out: "" });
});

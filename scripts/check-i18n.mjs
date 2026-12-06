// The language gate (sp9 spec §11.1, O18, plan P1): everything a person reads comes from the
// message catalogue, so a new language is one file. Plain Node over source text: nothing is built.
//
// Each finding is `<path>[:<line>]: <RULE>: <what>`; after them, once per rule, what to do instead.
// - I18N_LITERAL (i18n/literals.mjs), I18N_JOINED (i18n/joins.mjs): no literal where a person
//   reads it, and no message built by joining pieces. Read: the non-test source under src/ of apps/client,
//   apps/desktop and packages/ui; joins also in packages/client-core.
// - I18N_KEY_MISSING, I18N_ARGUMENTS, I18N_KEY_UNUSED (i18n/keys.mjs): a key that is used is in
//   the source catalogue, with exactly its arguments; a key in the catalogue is used. Read: the
//   same four roots.
// - I18N_BAD_LOCALE, I18N_BAD_MESSAGE, I18N_UNKNOWN_KEY, I18N_ARGUMENTS, I18N_BAD_CATALOGUE,
//   I18N_NO_DESCRIPTION (i18n/catalogue.mjs): the files under packages/i18n/messages/.
// - I18N_ERROR_UNWORDED, I18N_ERROR_LEDGER, I18N_ERROR_KEY (i18n/error-ledger.mjs): every error
//   code has its words or its line in scripts/i18n-error-ledger.json.
// Tests, specs, end-to-end runs and declaration files are not read (i18n/source.mjs). There is no
// comment that silences a finding: the escapes are the positions the rules do not read.
//
//   node scripts/check-i18n.mjs [--root <dir>]     the gate
//   node scripts/check-i18n.mjs --write-ledger     writes the ledger: the codes without words
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { readCatalogue } from "./i18n/catalogue.mjs";
import { codeOfKey, ERRORS, LEDGER, ledgerFindings, writeLedger } from "./i18n/error-ledger.mjs";
import { callFindings, keyUses } from "./i18n/keys.mjs";
import { joinFindings } from "./i18n/joins.mjs";
import { literalFindings } from "./i18n/literals.mjs";
import { isTestFile, parseSource, SOURCE, UNPARSED } from "./i18n/source.mjs";
import { report, rootArg, walk } from "./walk.mjs";

/** Where a person's text is written: read for literals. */
const SHOWN = ["apps/client/src/", "apps/desktop/src/", "packages/ui/src/"];
/** Where messages are asked for: read for keys and joins. */
const USES = [...SHOWN, "packages/client-core/src/"];
const under = (roots, path) => roots.some((root) => path.startsWith(root));

const AREA = "packages/i18n/messages/en/<area>.json";
/** What to do instead, by rule, in the order the closing lines are printed: a line, or two. A function is given whether the tree has a ledger. */
const INSTEAD = {
  I18N_PARSE: UNPARSED,
  I18N_LITERAL: [
    `a person reads this, so it is a message: add a key with a description to ${AREA}, run \`pnpm regen\`, and show it with t("<key>").` +
      " A number or a unit is an argument of a message, formatted by Intl (formatters(locale)); a format or codec name comes from data, not from a literal in the view; a command goes in <code>.",
    'if it is not text, say so by its place: one token in a component\'s prop that is not named for text (variant="primary", triggerKey="Enter"), a data-* attribute, or a table of keys under a name that is not text (labelKey).',
  ],
  I18N_JOINED:
    "word order differs between languages: pass the value to the message as an {argument} (ICU has plural and select; a list is formatters(locale).list)," +
    ' or, when the neighbour is a node such as an icon, give the message an element of its own: <span>{t("<key>")}</span>.' +
    " Any function called t or tPlugin is read as the message call, so curve.t(x) + 1 is refused too: one that is not the message call takes another name.",
  I18N_KEY_MISSING: `add the key, with its message and a description, to ${AREA} and run \`pnpm regen\`.`,
  I18N_ARGUMENTS: "a message is given exactly the arguments it names; a translation names its source message's, each of the same kind or plain text.",
  I18N_KEY_UNUSED:
    `delete the key and run \`pnpm regen\`, or use it: a key is used when product source under ${USES.map((root) => root.slice(0, -1)).join(", ")} writes it whole as a string.` +
    ' The keys of an error code ("error.<CODE>.message", ".fix", ".reason.<reason>") are looked up by the code and need no use.',
  I18N_NO_DESCRIPTION: 'a source entry is { "message", "description" }: the description tells a translator where the text is shown and what its arguments are.',
  I18N_BAD_LOCALE: "packages/i18n/messages/ holds the source language, en/<area>.json, and one <language tag>.json for each translation (pt-BR.json, zh-Hant.json).",
  I18N_UNKNOWN_KEY: "a translation holds keys of the source language only: rename the entry to the source key, or delete it.",
  I18N_ERROR_UNWORDED: (ledger) =>
    ledger
      ? `a new error code goes into ${LEDGER} in the commit that adds it to ${ERRORS} (the codes are sorted, one a line; \`node scripts/check-i18n.mjs --write-ledger\` writes the file).` +
        ' The task that shows the code writes "error.<CODE>.message" and "error.<CODE>.fix" in packages/i18n/messages/en/errors-<feature>.json and deletes the ledger line.'
      : undefined,
  I18N_ERROR_LEDGER: `${LEDGER} names the error codes that have no words yet and nothing else; \`node scripts/check-i18n.mjs --write-ledger\` writes it from ${ERRORS} and the catalogue.`,
  I18N_ERROR_KEY: 'an error code\'s words are two keys, "error.<CODE>.message" and "error.<CODE>.fix", and "error.<CODE>.reason.<reason>" for each of its reasons, for a code of the error list.',
};

/** The findings of the tree at `root`, `{ path, line?, at?, rule, what }`, and whether it has a ledger. */
function findingsOf(root) {
  const catalogue = readCatalogue(root);
  const findings = [...catalogue.findings];
  const { source, where, declared } = catalogue;
  if (source === null) return { findings, ledger: false };

  const errors = ledgerFindings(root, source, where);
  findings.push(...errors.findings);

  const names = (key) => Object.keys(declared.get(key) ?? {});
  const written = new Set();
  for (const path of walk(root)) {
    if (!under(USES, path) || !SOURCE.test(path) || isTestFile(path)) continue;
    let ast;
    try {
      ast = parseSource(readFileSync(join(root, path), "utf8"), path);
    } catch (e) {
      if (!(e instanceof SyntaxError)) throw e;
      findings.push({ path, line: e.loc?.line ?? 1, rule: "I18N_PARSE", what: e.message });
      continue;
    }
    const uses = keyUses(ast);
    for (const text of uses.written) written.add(text);
    for (const f of [...(under(SHOWN, path) ? literalFindings(ast) : []), ...joinFindings(ast), ...callFindings(uses.calls, source, names)]) findings.push({ path, ...f });
  }
  // An error code's words, and its reasons', are looked up by the code while running: no source names their keys.
  for (const key of Object.keys(source)) {
    if (!written.has(key) && codeOfKey(key) === undefined) findings.push({ ...where.get(key), rule: "I18N_KEY_UNUSED", what: `${JSON.stringify(key)} is used nowhere` });
  }
  return { findings, ledger: errors.ledger };
}

const order = (a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : (a.line ?? 0) - (b.line ?? 0) || (a.at ?? 0) - (b.at ?? 0));

/** The gate's lines for the tree at `root`: one per finding, then what to do instead, once per rule. */
export function violations(root) {
  const { findings, ledger } = findingsOf(root);
  const out = findings.sort(order).map((f) => `${f.path}${f.line === undefined ? "" : `:${f.line}`}: ${f.rule}: ${f.what}`);
  const found = new Set(findings.map((f) => f.rule));
  for (const [rule, instead] of Object.entries(INSTEAD)) {
    const text = typeof instead === "function" ? instead(ledger) : instead;
    if (found.has(rule) && text !== undefined) for (const line of [text].flat()) out.push(`${rule}: ${line}`);
  }
  return out;
}

if (import.meta.main) {
  const root = rootArg();
  if (process.argv.includes("--write-ledger")) {
    const { source, findings } = readCatalogue(root);
    if (source === null) report(findings.map((f) => `${f.path}: ${f.rule}: ${f.what}`));
    else writeLedger(root, source);
  } else report(violations(root));
}

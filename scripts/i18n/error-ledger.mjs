// check-i18n.mjs, the error ledger (sp9 spec X3): every code of the contracts' error list has
// words a person can read, a message and a fix, or is named in scripts/i18n-error-ledger.json as
// not yet worded. So a new code cannot be forgotten, and the ledger can only shrink:
// - a code that neither the catalogue nor the ledger names fails (I18N_ERROR_UNWORDED);
// - a code both name fails, and so does a ledger line that is no code, out of order or twice
//   there (I18N_ERROR_LEDGER);
// - a code's words are the two keys `error.<CODE>.message` and `error.<CODE>.fix`, both, and only
//   for a code of the list (I18N_ERROR_KEY).
// The ledger is `{ "codes": [...] }`, sorted, one code a line, so two lanes that add codes merge
// cleanly. Once every code is worded the file is deleted (plan Task 68) and the gate needs none.
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

export const ERRORS = "packages/contracts/errors.json";
export const LEDGER = "scripts/i18n-error-ledger.json";
const WORDS = "packages/i18n/messages/en/errors-<feature>.json";
const ERROR_KEY = /^error\.([A-Z][A-Z0-9_]*)\.(message|fix)$/;

/** The error code a catalogue key gives words to, or undefined. */
export const codeOfKey = (key) => ERROR_KEY.exec(key)?.[1];

/** The codes of the error list, in its order. */
const codesOf = (root) => JSON.parse(readFileSync(join(root, ERRORS), "utf8")).codes.map((entry) => entry.code);
const sorted = (codes) => [...codes].sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));

/** The codes the source catalogue has any words for. */
function worded(source) {
  const out = new Set();
  for (const key of Object.keys(source)) {
    const code = codeOfKey(key);
    if (code !== undefined) out.add(code);
  }
  return out;
}

/** Where a new code goes among the ledger's: `, after "X"`, `, before "Y"`, or nothing in an empty list. */
function placeOf(code, ledger) {
  const before = sorted(ledger).filter((c) => c < code).at(-1);
  if (before !== undefined) return `, after ${JSON.stringify(before)}`;
  const after = sorted(ledger).find((c) => c > code);
  return after === undefined ? "" : `, before ${JSON.stringify(after)}`;
}

/** The findings, `{ path, line?, rule, what }`, and `ledger`: whether the tree has the file. `where` is each source key's place. */
export function ledgerFindings(root, source, where) {
  const findings = [];
  const codes = codesOf(root);
  const known = new Set(codes);
  const words = worded(source);
  const has = existsSync(join(root, LEDGER));
  const text = has ? readFileSync(join(root, LEDGER), "utf8") : "";
  let ledger = [];
  if (has) {
    try {
      ledger = JSON.parse(text).codes;
      if (!Array.isArray(ledger) || ledger.some((code) => typeof code !== "string")) throw new Error('"codes" is not a list of codes');
    } catch (e) {
      return { ledger: has, findings: [{ path: LEDGER, rule: "I18N_ERROR_LEDGER", what: `not { "codes": [...] }: ${e.message}` }] };
    }
  }
  const named = new Set(ledger);
  const lineOf = (code) => {
    const at = text.indexOf(JSON.stringify(code));
    return at === -1 ? 1 : text.slice(0, at).split("\n").length;
  };

  for (const code of codes) {
    if (words.has(code) || named.has(code)) continue;
    const what = has
      ? `add ${JSON.stringify(code)} to "codes" in ${LEDGER}${placeOf(code, ledger)}`
      : `write ${JSON.stringify(`error.${code}.message`)} and ${JSON.stringify(`error.${code}.fix`)} in ${WORDS}`;
    findings.push({ path: ERRORS, rule: "I18N_ERROR_UNWORDED", what: `${code} has no words for a person: ${what}` });
  }
  ledger.forEach((code, i) => {
    const ledgered = (what) => findings.push({ path: LEDGER, line: lineOf(code), rule: "I18N_ERROR_LEDGER", what });
    if (i > 0 && !(ledger[i - 1] < code)) ledgered(`${JSON.stringify(code)} is out of order: the codes are sorted and each is named once`);
    else if (!known.has(code)) ledgered(`${code} is not a code of ${ERRORS}: delete this line`);
    else if (words.has(code)) ledgered(`${code} has its words in the catalogue: delete this line`);
  });
  for (const key of Object.keys(source)) {
    const code = codeOfKey(key);
    if (code === undefined) continue;
    const other = key.endsWith(".message") ? `error.${code}.fix` : `error.${code}.message`;
    if (!known.has(code)) findings.push({ ...where.get(key), rule: "I18N_ERROR_KEY", what: `${JSON.stringify(key)} names no code of ${ERRORS}` });
    else if (!Object.hasOwn(source, other)) findings.push({ ...where.get(key), rule: "I18N_ERROR_KEY", what: `${JSON.stringify(key)} has no ${JSON.stringify(other)} beside it` });
  }
  return { ledger: has, findings };
}

/** Writes the ledger of the tree at `root`: the codes of the error list that the catalogue has no words for. */
export function writeLedger(root, source) {
  const words = worded(source);
  writeFileSync(join(root, LEDGER), `${JSON.stringify({ codes: sorted(codesOf(root).filter((code) => !words.has(code))) }, null, 2)}\n`);
}

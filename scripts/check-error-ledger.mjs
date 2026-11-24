// The error catalogue's history (arch D51, #323): codes are append-only. `fin-errors`' own test
// (`ledger_holds`) compares the ledger `crates/fin-errors/tests/data/classes.txt` with the rows of
// one tree, so a class edited in both, a code deleted from both, or a new `Open` row with a new
// `untyped.txt` line all pass it. This gate compares the head with the merge base of it and the
// integration branch (the range is `check-commit-messages.mjs`'s: FIN_GATE_BASE, else the
// integration branch; FIN_GATE_HEAD, else HEAD), as `check-sdk-surface.mjs` does:
// - every ledger line of the base is still there unchanged (ERROR_CLASS_CHANGED,
//   ERROR_CODE_REMOVED; a retired code keeps its row and its line, so a code missing from the
//   head is always ERROR_CODE_REMOVED, whatever the breaks file lists);
// - no code has two head lines (ERROR_LEDGER_DUPLICATE), so the gate does not lean on
//   `ledger_holds` for that;
// - `untyped.txt` only shrinks: every line of the head is a line of the base
//   (ERROR_NEWLY_UNTYPED); a base without the file allows any content, once.
// The only exceptions are the entries of `scripts/error-ledger-breaks.json` (read at the head):
// `{"breaks": [{code, from, to, issue}]}`, `from` and `to` classes for a changed class, or `from`
// "typed" and `to` "untyped" for a code of the base ledger whose details type was dropped (a new
// code never starts out untyped); `issue` is the issue that decided it (`#123`). A changed class
// is a breaking step (D39). A malformed file is ERROR_LEDGER_BREAKS_INVALID.
// One more kind admits, once, a code that was raised before the catalogue knew it (#323):
// `from` "uncatalogued", `to` "untyped" lets a code the base ledger lacks start out in
// `untyped.txt`, but only when the base tree's `crates`, `apps` or `packages` sources already hold
// its literal `"CODE"` (one `git grep` at the merge base), so the entry cannot admit an invented
// code. Once merged the code is in the base ledger and the entry no longer applies.
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { range } from "./check-commit-messages.mjs";
import { rootArg } from "./walk.mjs";

export const LEDGER = "crates/fin-errors/tests/data/classes.txt";
export const UNTYPED = "crates/fin-errors/tests/data/untyped.txt";
export const BREAKS = "scripts/error-ledger-breaks.json";
const CLASSES = ["usage", "validation", "conflict", "unavailable", "internal", "denied", "pending"];

const CODE = /^[A-Z][A-Z0-9_]*$/;
const invalid = (m) => new Error(`ERROR_LEDGER_BREAKS_INVALID: ${m}`);

/** Validated entries of the breaks file's JSON `text`; throws ERROR_LEDGER_BREAKS_INVALID. */
export function parseBreaks(text) {
  let doc;
  try {
    doc = JSON.parse(text);
  } catch (e) {
    throw invalid(`${BREAKS} is not JSON: ${e.message}`);
  }
  if (!doc || !Array.isArray(doc.breaks)) throw invalid(`${BREAKS}: needs a "breaks" array`);
  const seen = new Set();
  return doc.breaks.map((e, i) => {
    const where = `${BREAKS} breaks[${i}]`;
    for (const k of ["code", "from", "to", "issue"]) {
      if (typeof e?.[k] !== "string" || !e[k]) throw invalid(`${where}: "${k}" must be a non-empty string`);
    }
    if (!CODE.test(e.code)) throw invalid(`${where}: "code" must match ${CODE.source}`);
    if (!/^#\d+$/.test(e.issue)) throw invalid(`${where}: "issue" must be an issue reference such as #323`);
    const toUntyped = e.from === "typed" || e.from === "uncatalogued";
    if (!toUntyped && !CLASSES.includes(e.from)) throw invalid(`${where}: "from" must be a class, "typed" or "uncatalogued"`);
    if (toUntyped && e.to !== "untyped") throw invalid(`${where}: "to" must be "untyped" (from "${e.from}")`);
    if (!toUntyped && !CLASSES.includes(e.to)) throw invalid(`${where}: "to" must be a class, or (from "typed" or "uncatalogued") "untyped"; a removed code stays as a retired row`);
    const key = `${e.code}\t${e.from}\t${e.to}`;
    if (seen.has(key)) throw invalid(`${where}: a duplicate of an earlier entry for ${e.code} (${e.from} to ${e.to})`);
    seen.add(key);
    return { code: e.code, from: e.from, to: e.to, issue: e.issue };
  });
}

/** Each code of the ledger `text` with every class its lines give it, in line order. */
const ledgerOf = (text) => {
  const m = new Map();
  for (const line of (text ?? "").split("\n").filter(Boolean)) {
    const [code, cls] = line.split("\t");
    m.set(code, [...(m.get(code) ?? []), cls]);
  }
  return m;
};
const linesOf = (text) => new Set((text ?? "").split("\n").filter(Boolean));

/** The codes of `uncatalogued` break entries, the gate's only `git grep`s. */
export const uncatalogued = (breaks) => breaks.filter((b) => b.from === "uncatalogued").map((b) => b.code);

/**
 * The findings for the base's `{classes, untyped, raised}` against the head's `{classes, untyped}`
 * (a text undefined: no file). `raised` is the set of codes whose literal the base sources hold
 * (asked only for `uncatalogued` entries).
 */
export function compare(before, after, breaks) {
  const allowed = (code, from, to) => breaks.some((b) => b.code === code && b.from === from && b.to === to);
  const out = [];
  const was = ledgerOf(before.classes);
  const head = ledgerOf(after.classes);
  for (const [code, cls] of head) {
    if (cls.length > 1) out.push(`ERROR_LEDGER_DUPLICATE: ${code} has ${cls.length} lines in ${LEDGER} (${cls.join(", ")}); a code has one line`);
  }
  if (before.classes !== undefined && after.classes === undefined) out.push(`ERROR_CODE_REMOVED: ${LEDGER} is gone`);
  else for (const [code, [cls]] of was) {
    const now = head.get(code);
    if (now === undefined) {
      out.push(`ERROR_CODE_REMOVED: ${code} (${cls}) left the ledger; codes are never removed: retire the row instead`);
    } else if (now.length === 1 && now[0] !== cls && !allowed(code, cls, now[0])) {
      out.push(`ERROR_CLASS_CHANGED: ${code} was ${cls}, is ${now[0]}; a code never changes class (a breaking step, D39): add a new code, or list the break in ${BREAKS}`);
    }
  }
  // A deleted list would let the next branch start one afresh: empty it instead.
  if (before.untyped !== undefined && after.untyped === undefined) out.push(`ERROR_CODE_REMOVED: ${UNTYPED} is gone; leave it empty instead`);
  else if (before.untyped !== undefined) {
    const listed = linesOf(before.untyped);
    for (const code of linesOf(after.untyped)) {
      if (listed.has(code) || (was.has(code) && allowed(code, "typed", "untyped"))) continue;
      if (allowed(code, "uncatalogued", "untyped")) {
        if (was.has(code)) {
          out.push(`ERROR_NEWLY_UNTYPED: ${code} is listed in ${UNTYPED} as "uncatalogued", but the base ledger already has it: it stays typed`);
          continue;
        }
        if (before.raised?.has(code)) continue;
        out.push(`ERROR_NEWLY_UNTYPED: ${code} is listed in ${UNTYPED} as "uncatalogued", but no base source under crates, apps or packages holds "${code}": a new code declares its details type`);
        continue;
      }
      out.push(`ERROR_NEWLY_UNTYPED: ${code} is listed in ${UNTYPED}, but the base does not list it: a new code declares its details type, and a typed one stays typed`);
    }
  }
  return out;
}

/** Whether the tree at `rev` holds the literal `"code"` in a non-test source under crates, apps or packages. */
function raisedAt(root, rev, code) {
  const r = spawnSync("git", ["grep", "-q", "-F", "-e", `"${code}"`, rev, "--", "crates", "apps", "packages", ":!**/test/**", ":!**/tests/**", ":!*.test.*", ":!*_tests.rs"], { cwd: root, encoding: "utf8" });
  if (r.status !== 0 && r.status !== 1) throw new Error(`ERROR_LEDGER_BASE_UNAVAILABLE: git grep at ${rev} failed: ${r.stderr.trim()}`);
  return r.status === 0;
}

function show(root, rev, file) {
  const r = spawnSync("git", ["show", `${rev}:${file}`], { cwd: root, encoding: "utf8", maxBuffer: 1 << 26 });
  return r.status === 0 ? r.stdout : undefined;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const root = rootArg();
  const r = range(root);
  const fail = (m) => {
    process.stderr.write(`ERROR_LEDGER_BASE_UNAVAILABLE: ${m}\n`);
    process.exit(1);
  };
  if (r.error !== undefined) fail(r.error);
  const mb = spawnSync("git", ["merge-base", r.base, r.head], { cwd: root, encoding: "utf8" });
  if (mb.status !== 0) fail(`no merge base of ${r.base} and ${r.head}`);
  const base = mb.stdout.trim();
  const at = (rev) => ({ classes: show(root, rev, LEDGER), untyped: show(root, rev, UNTYPED) });
  const breaksText = show(root, r.head, BREAKS);
  let breaks = [];
  try {
    if (breaksText !== undefined) breaks = parseBreaks(breaksText);
  } catch (e) {
    process.stderr.write(`${e.message}\n`);
    process.exit(1);
  }
  let before;
  try {
    before = { ...at(base), raised: new Set(uncatalogued(breaks).filter((code) => raisedAt(root, base, code))) };
  } catch (e) {
    fail(e.message.replace(/^ERROR_LEDGER_BASE_UNAVAILABLE: /, ""));
  }
  const findings = compare(before, at(r.head), breaks);
  for (const f of findings) process.stderr.write(`${f}\n`);
  if (findings.length > 0) process.exit(1);
  process.stdout.write(`error ledger: ${ledgerOf(at(r.head).classes).size} codes, none changed or removed since ${base.slice(0, 12)}\n`);
}

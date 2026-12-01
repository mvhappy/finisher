// The flaky-test quarantine list (scripts/flaky-quarantine.json) stays honest: a well-formed list
// of `{ id, issue, added }`, sorted by id, each id once, each issue an open issue titled
// `Flaky: …`, so an entry goes with its issue's closing (land-check.sh names a quarantined flake
// in its summary and comments on the issue: scripts/land-quarantine.mjs). The issues are read
// through `gt` (scripts/gitea-issues.mjs). Offline-tolerant: when the forge cannot be reached (no
// `gt`, no account, a timeout) the issue checks are skipped with a warning and only the list's own
// form is checked; it never fails because of the network.
// FIN_QUARANTINE_ISSUES=<file>: a JSON object {"<N>": {"state", "title"} | {"missing": true} |
// {"offline": "<why>"}} answers the lookups instead (the gate's tests).
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { getIssue } from "./gitea-issues.mjs";
import { readList } from "./land-quarantine.mjs";
import { report, rootArg } from "./walk.mjs";

export const FILE = "scripts/flaky-quarantine.json";
const KEYS = ["added", "id", "issue"];

/** The list's own faults: shape, fields, duplicates, order. */
export function formProblems(entries) {
  const out = [];
  const seen = new Set();
  let prev;
  entries.forEach((e, i) => {
    const at = `${FILE}[${i}]`;
    if (e === null || typeof e !== "object" || Array.isArray(e)) return out.push(`${at}: not an object {id, issue, added}`);
    for (const k of KEYS) if (!(k in e)) out.push(`${at}: lacks "${k}"`);
    for (const k of Object.keys(e)) if (!KEYS.includes(k)) out.push(`${at}: unknown field "${k}"`);
    if ("id" in e) {
      if (typeof e.id !== "string" || e.id.trim() === "" || e.id !== e.id.trim()) out.push(`${at}: "id" is not a trimmed, non-empty string`);
      else {
        if (seen.has(e.id)) out.push(`${at}: id repeats: ${e.id}`);
        seen.add(e.id);
        if (prev !== undefined && e.id < prev) out.push(`${at}: not sorted by id (${JSON.stringify(e.id)} after ${JSON.stringify(prev)})`);
        prev = e.id;
      }
    }
    if ("issue" in e && !(Number.isInteger(e.issue) && e.issue > 0)) out.push(`${at}: "issue" is not an issue number`);
    if ("added" in e && !isDate(e.added)) out.push(`${at}: "added" is not a date YYYY-MM-DD: ${JSON.stringify(e.added)}`);
  });
  return out;
}

/** Whether `s` is a real calendar date, `YYYY-MM-DD`. */
export function isDate(s) {
  if (typeof s !== "string" || !/^\d{4}-\d{2}-\d{2}$/.test(s)) return false;
  const d = new Date(`${s}T00:00:00Z`);
  return !Number.isNaN(d.getTime()) && d.toISOString().slice(0, 10) === s;
}

/**
 * The faults of `entries` (a list that passed formProblems) against the issues, and the warnings.
 * `lookup(n)` resolves `{state, title}`, `{missing: true}` or `{offline: why}`.
 */
export async function issueProblems(entries, lookup) {
  const issues = [...new Set(entries.map((e) => e.issue))];
  const answers = new Map(await Promise.all(issues.map(async (n) => [n, await lookup(n)])));
  const problems = [];
  const offline = [];
  const stale = [];
  for (const e of entries) {
    const a = answers.get(e.issue);
    const at = `${FILE}: ${JSON.stringify(e.id)} (#${e.issue})`;
    if (a.offline) {
      if (!offline.includes(a.offline)) offline.push(a.offline);
    } else if (a.missing) problems.push(`${at}: issue #${e.issue} does not exist`);
    // Closed (the flake was fixed, the issue closed after it landed): a warning, not a fault, so a
    // fix that lands elsewhere never turns every later check red; the next change removes it.
    else if (a.state === "closed") stale.push(`${at}: issue #${e.issue} is closed: remove it in your next change to scripts/flaky-quarantine.json`);
    else if (a.state !== "open") problems.push(`${at}: issue #${e.issue} is ${a.state}: remove the entry`);
    else if (!a.title.startsWith("Flaky:")) problems.push(`${at}: issue #${e.issue} is not titled "Flaky: …" (${JSON.stringify(a.title)})`);
  }
  const warnings = offline.length ? [`check-flaky-quarantine: warning: could not read the issues, so they are not checked (${offline.join("; ")})`] : [];
  for (const w of stale) warnings.push(`check-flaky-quarantine: warning: ${w}`);
  return { problems, warnings };
}

/** The lookup of FIN_QUARANTINE_ISSUES (a fixture file), else `gt`. */
export function lookupFrom(env, cwd) {
  if (!env.FIN_QUARANTINE_ISSUES) return (n) => getIssue(n, { cwd, env });
  const fixture = JSON.parse(readFileSync(env.FIN_QUARANTINE_ISSUES, "utf8"));
  return (n) => fixture[n] ?? { missing: true };
}

/** What the gate prints for the list at `root`: `{ violations, warnings }`. */
export async function check(root, lookup) {
  const list = readList(join(root, FILE));
  if (list.error) return { violations: [`${FILE}: ${list.error}`], warnings: [] };
  const form = formProblems(list.entries);
  if (form.length) return { violations: form, warnings: [] };
  const { problems, warnings } = await issueProblems(list.entries, lookup);
  return { violations: problems, warnings };
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const root = rootArg();
  const { violations, warnings } = await check(root, lookupFrom(process.env, root));
  for (const w of warnings) console.log(w);
  report(violations);
}

// The flaky-test quarantine's report for land-check.sh (its summary calls it):
//
//   node scripts/land-quarantine.mjs <flaky file>
//
// The flaky file is land-check's list of tests that failed in their group and passed on the rerun
// (one id per line, as land-vitest.mjs and land-rust-tests.mjs write $LAND_FLAKY_FILE). Each id on
// scripts/flaky-quarantine.json (a known flake with an open `Flaky:` issue) gets a
// `  quarantined flake: <id> (#N)` line on stdout, and each id not on it a `  flaky, not quarantined:
// <id>: file a Flaky: issue and add it` line (a new flake must not pass unseen); and, when the check runs in the merge queue's
// runner (LAND_ENTRIES set, LAND_PRESUBMIT_RESULT not: land submit's presubmit is a dry run), one
// comment per issue naming the test(s), the range LAND_BASE..LAND_HEAD and the date.
// It records and reports; it never changes a verdict: the rerun-once policy is land-check's, and a
// test that failed again on its rerun is not in the flaky file. Any trouble (an unreadable list, a
// comment that did not post) is a warning on stderr and exit 0.
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { addComment } from "./gitea-issues.mjs";

export const LIST = new URL("./flaky-quarantine.json", import.meta.url);
/** Most `quarantined flake:` lines printed: land-runner mails only the last 60 lines of a check. */
export const MAX_LINES = 10;

/** The quarantine list at `file`: `{ entries }`, or `{ error }` when it cannot be read as a list. */
export function readList(file = LIST) {
  let text;
  try {
    text = readFileSync(file, "utf8");
  } catch (e) {
    return { error: `${e.code === "ENOENT" ? "missing" : "unreadable"} (${e.message})` };
  }
  try {
    const entries = JSON.parse(text);
    return Array.isArray(entries) ? { entries } : { error: "not a JSON array" };
  } catch (e) {
    return { error: `not valid JSON (${e.message})` };
  }
}

/** The day of `date` in Europe/Berlin, `YYYY-MM-DD`. */
export const berlinDay = (date) => new Intl.DateTimeFormat("sv-SE", { timeZone: "Europe/Berlin" }).format(date);

/** The comment for `issue`: the tests of it that passed on their rerun in the range. */
export function commentBody(ids, range, day) {
  return [
    `A known flake of this issue failed beside the other tests of a merge-queue check and passed on its rerun alone (range \`${range}\`, ${day}):`,
    "",
    ...ids.map((id) => `- \`${id}\``),
    "",
    "The check passed this test on its rerun, as it does for any test that fails once; the quarantine only records the occurrence.",
  ].join("\n");
}

/**
 * Reports the quarantined ones of `flaky` (an array of ids) and, in the runner, comments.
 * `comment(issue, body)` resolves `{ ok }` or `{ error }`. Returns `{ lines, warnings, commented }`.
 */
export async function quarantineReport({ flaky, entries, env = process.env, comment = addComment, now = new Date() }) {
  const byId = new Map(entries.filter((e) => e && typeof e.id === "string" && Number.isInteger(e.issue)).map((e) => [e.id, e.issue]));
  const ids = [...new Set(flaky)];
  const hits = ids.filter((id) => byId.has(id)).map((id) => ({ id, issue: byId.get(id) }));
  const unlisted = ids.filter((id) => !byId.has(id));
  const all = [
    ...hits.map((h) => `  quarantined flake: ${h.id} (#${h.issue})`),
    ...unlisted.map((id) => `  flaky, not quarantined: ${id}: file a Flaky: issue and add it to scripts/flaky-quarantine.json`),
  ];
  const lines = all.slice(0, MAX_LINES);
  if (all.length > MAX_LINES) lines.push(`  … and ${all.length - MAX_LINES} more: see the FLAKY blocks in the log`);
  const warnings = [];
  const commented = [];
  // Only the merge queue's runner comments: a presubmit (land submit) is a dry run of the same check.
  if (!env.LAND_ENTRIES || env.LAND_PRESUBMIT_RESULT) return { lines, warnings, commented };
  const range = `${env.LAND_BASE ?? "?"}..${env.LAND_HEAD ?? "?"}`;
  const perIssue = new Map();
  for (const h of hits) perIssue.set(h.issue, [...(perIssue.get(h.issue) ?? []), h.id]);
  for (const [issue, ids] of perIssue) {
    let r;
    try {
      r = await comment(issue, commentBody(ids, range, berlinDay(now)));
    } catch (e) {
      r = { error: String(e?.message ?? e) };
    }
    if (r?.ok) commented.push(issue);
    else warnings.push(`land-quarantine: could not comment on #${issue}: ${r?.error ?? "no answer"}`);
  }
  return { lines, warnings, commented };
}

async function main() {
  const file = process.argv[2];
  if (!file) {
    console.error("usage: node scripts/land-quarantine.mjs <flaky file>");
    return;
  }
  const list = readList();
  if (list.error) {
    console.error(`land-quarantine: scripts/flaky-quarantine.json is ${list.error}: no quarantine report`);
    return;
  }
  let flaky;
  try {
    flaky = readFileSync(file, "utf8").split("\n").map((l) => l.trim()).filter(Boolean);
  } catch (e) {
    console.error(`land-quarantine: cannot read ${file}: ${e.message}`);
    return;
  }
  const { lines, warnings } = await quarantineReport({ flaky, entries: list.entries });
  for (const l of lines) console.log(l);
  for (const w of warnings) console.error(w);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  try {
    await main();
  } catch (e) {
    console.error(`land-quarantine: ${e?.message ?? e}`);
  }
  process.exitCode = 0; // never a verdict
}

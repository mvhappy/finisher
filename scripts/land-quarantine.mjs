// The flaky-test quarantine's report for land-check.sh (its summary calls it):
//
//   node scripts/land-quarantine.mjs <flaky file>
//
// The flaky file is land-check's list of tests that failed in their group and passed on the rerun
// (one id per line, as land-vitest.mjs and land-rust-tests.mjs write $LAND_FLAKY_FILE). Each id on
// scripts/flaky-quarantine.json (a known flake with an open `Flaky:` issue) gets a
// `  quarantined flake: <id> (#N)` line on stdout, and each id not on it a `  flaky, not quarantined:
// <id>: file a Flaky: issue and add it` line (a new flake must not pass unseen). Ids are matched with
// the file part of a vitest id in `/` form (Windows reports backslashes; the test name is left as it
// is), and a Rust binary that plain cargo reports whole matches the listed tests of that binary
// (`(#N, binary-level)`).
// These lines never touch the network. When the check runs in the merge queue's runner (LAND_ENTRIES
// set, LAND_PRESUBMIT_RESULT not: land submit's presubmit is a dry run), one comment per issue naming
// the test(s), the range LAND_BASE..LAND_HEAD and the date is posted by a detached process that the
// check never waits for (60 s in all at most; its lines go to $LAND_QUARANTINE_LOG, by default
// ~/.local/state/land/quarantine-comments.log), so the forge's latency can change neither a verdict
// nor the check's duration. LAND_QUARANTINE_SYNC=1 posts in the foreground instead (the tests).
// It records and reports; it never changes a verdict: the rerun-once policy is land-check's, and a
// test that failed again on its rerun is not in the flaky file. Any trouble is a warning on stderr
// (or in the log) and exit 0.
import { spawn } from "node:child_process";
import { closeSync, mkdirSync, mkdtempSync, openSync, readFileSync, rmdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { addComment, getIssue } from "./gitea-issues.mjs";

export const LIST = new URL("./flaky-quarantine.json", import.meta.url);
/** Most summary lines printed: land-runner mails only the last 60 lines of a check. */
export const MAX_LINES = 10;
/** The whole detached posting's limit. */
export const POST_LIMIT_MS = 60_000;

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

/** A test id with the file part of a vitest id (before the first " > ") in `/` form; the name as it is. */
export function normalId(id) {
  const at = id.indexOf(" > ");
  return at < 0 ? id : `${id.slice(0, at).replaceAll("\\", "/")}${id.slice(at)}`;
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

/** Whether this check is the merge queue's runner (not a presubmit, not a check by hand). */
export const inRunner = (env) => Boolean(env.LAND_ENTRIES) && !env.LAND_PRESUBMIT_RESULT;

/**
 * The summary lines for `flaky` (an array of ids) and, in the runner, what to comment: `{ lines,
 * pending }`, `pending` a list of `{ issue, ids }`. No network.
 */
export function report({ flaky, entries, env = process.env }) {
  const listed = entries.filter((e) => e && typeof e.id === "string" && Number.isInteger(e.issue));
  const byId = new Map(listed.map((e) => [normalId(e.id), e.issue]));
  const quarantined = [];
  const unlisted = [];
  const hits = [];
  for (const id of [...new Set(flaky.map(normalId))]) {
    if (byId.has(id)) {
      hits.push({ id, issue: byId.get(id) });
      quarantined.push(`  quarantined flake: ${id} (#${byId.get(id)})`);
      continue;
    }
    // Plain cargo names a whole binary (`crate::binary`): it holds the listed tests of that binary.
    const inBinary = id.includes(" ") ? [] : listed.filter((e) => normalId(e.id).startsWith(`${id} `));
    if (inBinary.length > 0) {
      for (const issue of [...new Set(inBinary.map((e) => e.issue))]) {
        hits.push({ id, issue });
        quarantined.push(`  quarantined flake: ${id} (#${issue}, binary-level)`);
      }
      continue;
    }
    unlisted.push(`  flaky, not quarantined: ${id}: file a Flaky: issue and add it to scripts/flaky-quarantine.json`);
  }
  const all = [...quarantined, ...unlisted];
  const lines = all.slice(0, MAX_LINES);
  if (all.length > MAX_LINES) lines.push(`  … and ${all.length - MAX_LINES} more: see the FLAKY blocks in the log`);
  const perIssue = new Map();
  for (const h of hits) perIssue.set(h.issue, [...new Set([...(perIssue.get(h.issue) ?? []), h.id])]);
  const pending = inRunner(env) ? [...perIssue].map(([issue, ids]) => ({ issue, ids })) : [];
  return { lines, pending };
}

/**
 * Posts `pending` (`comment(issue, body)` resolves `{ ok }` or `{ error }`), skipping an issue that
 * `lookup(n)` finds closed (its fix landed; the entry is stale, the gate already says so): no noise.
 * `{ warnings, commented, skipped }`.
 */
export async function postComments({ pending, range, day, comment = addComment, lookup = getIssue }) {
  const warnings = [];
  const commented = [];
  const skipped = [];
  for (const { issue, ids } of pending) {
    let state;
    try {
      state = (await lookup(issue))?.state;
    } catch {
      state = undefined; // no answer: comment as before
    }
    if (state === "closed") {
      skipped.push(issue);
      continue;
    }
    let r;
    try {
      r = await comment(issue, commentBody(ids, range, day));
    } catch (e) {
      r = { error: String(e?.message ?? e) };
    }
    if (r?.ok) commented.push(issue);
    else warnings.push(`land-quarantine: could not comment on #${issue}: ${r?.error ?? "no answer"}`);
  }
  return { warnings, commented, skipped };
}

/** Where the detached posting writes its lines. */
export const logFile = (env) => env.LAND_QUARANTINE_LOG || join(env.XDG_STATE_HOME || join(env.HOME || tmpdir(), ".local", "state"), "land", "quarantine-comments.log");

const JOB_DIR_PREFIX = ".land-quarantine-";

/** Removes only `job.json` and the `.land-quarantine-*` directory itself (never recurses into an arbitrary path). */
function cleanupJobDir(box) {
  if (!box || !basename(box).startsWith(JOB_DIR_PREFIX)) return;
  rmSync(join(box, "job.json"), { force: true });
  try {
    rmdirSync(box);
  } catch {
    // Already gone or holds unexpected entries; never remove anything else.
  }
}

/** Writes `job` into a fresh private directory under `dir` (never follows a symlink); returns the directory path. */
export function writeJobDir(job, dir) {
  const box = mkdtempSync(join(dir, JOB_DIR_PREFIX));
  try {
    writeFileSync(join(box, "job.json"), JSON.stringify(job), { flag: "wx", mode: 0o600 });
  } catch (e) {
    cleanupJobDir(box);
    throw e;
  }
  return box;
}

/** Hands `job` to a detached `--post` process that the caller never waits for. */
function postDetached(job, env) {
  const log = logFile(env);
  const logDir = dirname(log);
  mkdirSync(logDir, { recursive: true });
  const box = writeJobDir(job, logDir);
  let fd;
  try {
    fd = openSync(log, "a");
    const child = spawn(process.execPath, [fileURLToPath(import.meta.url), "--post", box], { detached: true, stdio: ["ignore", fd, fd], env });
    child.unref();
  } catch (e) {
    cleanupJobDir(box);
    throw e;
  } finally {
    if (fd !== undefined) closeSync(fd);
  }
}

async function post(box) {
  if (!box || !basename(box).startsWith(JOB_DIR_PREFIX)) {
    console.error(`land-quarantine: refusing --post outside a ${JOB_DIR_PREFIX}* directory`);
    return;
  }
  let job;
  try {
    job = JSON.parse(readFileSync(join(box, "job.json"), "utf8"));
  } finally {
    cleanupJobDir(box);
  }
  const cap = setTimeout(() => {
    console.log(`land-quarantine: gave up posting after ${POST_LIMIT_MS / 1000} s (range ${job.range})`);
    process.exit(0);
  }, POST_LIMIT_MS);
  const { warnings, commented, skipped } = await postComments(job);
  clearTimeout(cap);
  for (const w of warnings) console.log(w);
  if (skipped.length) console.log(`land-quarantine: no comment on ${skipped.map((n) => `#${n}`).join(", ")}: closed (remove the entry)`);
  if (commented.length) console.log(`land-quarantine: commented on ${commented.map((n) => `#${n}`).join(", ")} (range ${job.range}, ${job.day})`);
}

async function main(argv, env) {
  if (argv[0] === "--post") return post(argv[1]);
  const file = argv[0];
  if (!file) return console.error("usage: node scripts/land-quarantine.mjs <flaky file>");
  const list = readList();
  if (list.error) return console.error(`land-quarantine: scripts/flaky-quarantine.json is ${list.error}: no quarantine report`);
  let flaky;
  try {
    flaky = readFileSync(file, "utf8").split("\n").map((l) => l.trim()).filter(Boolean);
  } catch (e) {
    return console.error(`land-quarantine: cannot read ${file}: ${e.message}`);
  }
  const { lines, pending } = report({ flaky, entries: list.entries, env });
  for (const l of lines) console.log(l);
  if (pending.length === 0) return;
  const job = { pending, range: `${env.LAND_BASE ?? "?"}..${env.LAND_HEAD ?? "?"}`, day: berlinDay(new Date()) };
  if (env.LAND_QUARANTINE_SYNC === "1") {
    for (const w of (await postComments(job)).warnings) console.error(w);
    return;
  }
  postDetached(job, env);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  try {
    await main(process.argv.slice(2), process.env);
  } catch (e) {
    console.error(`land-quarantine: ${e?.message ?? e}`);
  }
  process.exitCode = 0; // never a verdict
}

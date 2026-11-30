// No new wall-clock waits in tests (owner 2026-11-30: no flaky tests). Nearly every flaky test
// of #982–#1026 failed beside other tests under load and passed alone: a sleep stood in for a sync
// point, a deadline shorter than the test's own timeout ran out, or a test asserted how many
// milliseconds something took. Such a wait passes on the machine it was written on and fails on a
// loaded one. A test waits on a condition or an event instead (`apps/finisherd/test/support/jobs.ts`
// `until`, a rig's `wait`, `expect.poll`; their floor is `hang-guard.ts`), syncs on a latch the code
// under test opens (a test hook), or moves a test clock.
//
// A ratchet: `scripts/test-waits-baseline.json` holds each test file's count of these waits as
// they stood when the check came in, and a file may only go down. A new test file starts at 0.
//   node scripts/check-test-waits.mjs            # fails when a file has more than its baseline
//   node scripts/check-test-waits.mjs --update   # writes the current counts (after lowering some)
// A wait that is the point of the test (a timer's own test, a stall the test provokes on purpose)
// says so on its line or the line above: `// wall-clock: <why>`; it is not counted.
// Not covered: Rust `#[cfg(test)]` modules inside `src/` (their files are product code too).
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { report, rootArg, walk } from "./walk.mjs";

export const BASELINE = "scripts/test-waits-baseline.json";
const TS = /\.(ts|tsx|mts|cts|js|mjs|cjs)$/;
const TS_TEST = /(\.test\.|(^|\/)tests?\/)/;
const RS_TEST = /^crates\/.+\/tests\/.+\.rs$/;
// The one floor of the helpers' waits (what the waits are measured against), and this check's own
// tests, whose waits are strings it counts.
const EXEMPT = new Set(["apps/finisherd/test/support/hang-guard.ts", "scripts/check-test-waits.test.mjs"]);
const MARK = /wall-clock:/;

/** What counts, per language: each pattern's every match on a line that is not a comment. */
export const PATTERNS = {
  ts: [
    /setTimeout\(\s*\w+\s*,\s*[\d_]+\s*\)/g, // `new Promise((r) => setTimeout(r, 20))`: a sleep
    /\b(?:sleep|delay)\(\s*[\d_]+/g, // a sleep helper with a literal duration
    /\bDate\.now\(\)\s*\+/g, // a wall-clock deadline
    /\b(?:Date|performance)\.now\(\)\s*-\s*[\w(]/g, // an elapsed time (a budget or a pace)
    /\bvi\.(?:waitFor|waitUntil)\(/g, // `vi.waitFor`'s 1 s default deadline
  ],
  rs: [
    /\bsleep\(/g, // `thread::sleep`, `tokio::time::sleep`
    /\bInstant::now\(\)\s*\+/g, // a wall-clock deadline
    /\.elapsed\(\)/g, // an elapsed time (a budget or a deadline loop)
  ],
};

/** The language of a test file at `path`, or undefined for any other file. */
export function testLanguage(path) {
  if (EXEMPT.has(path)) return undefined;
  if (RS_TEST.test(path)) return "rs";
  if (TS.test(path) && TS_TEST.test(path) && !path.includes("/generated/")) return "ts";
  return undefined;
}

/** The count of wall-clock waits in `text`, a test file in `lang`. */
export function countWaits(text, lang) {
  const lines = text.split("\n");
  let n = 0;
  lines.forEach((line, i) => {
    const code = line.trimStart();
    if (code.startsWith("//") || code.startsWith("*") || code.startsWith("/*")) return;
    if (MARK.test(line) || (i > 0 && MARK.test(lines[i - 1]))) return;
    for (const p of PATTERNS[lang]) n += [...line.matchAll(p)].length;
  });
  return n;
}

export function currentCounts(root) {
  const counts = {};
  for (const path of walk(root)) {
    const lang = testLanguage(path);
    if (lang === undefined) continue;
    const n = countWaits(readFileSync(join(root, path), "utf8"), lang);
    if (n > 0) counts[path] = n;
  }
  return Object.fromEntries(Object.entries(counts).sort(([a], [b]) => (a < b ? -1 : 1)));
}

function readBaseline(root) {
  try {
    return JSON.parse(readFileSync(join(root, BASELINE), "utf8"));
  } catch (e) {
    if (e.code === "ENOENT") return {};
    throw e;
  }
}

/** The violations of `counts` against `baseline`: every file above its allowed count. */
export function violationsOf(counts, baseline) {
  return Object.entries(counts)
    .filter(([path, n]) => n > (baseline[path] ?? 0))
    .map(([path, n]) => `${path}: ${n} wall-clock waits > ${baseline[path] ?? 0} allowed`);
}

if (import.meta.url === `file://${process.argv[1]}` || process.argv[1]?.endsWith("check-test-waits.mjs")) {
  const root = rootArg();
  const counts = currentCounts(root);
  if (process.argv.includes("--update")) {
    writeFileSync(join(root, BASELINE), `${JSON.stringify(counts, null, 2)}\n`);
    const total = Object.values(counts).reduce((a, b) => a + b, 0);
    console.log(`check-test-waits: wrote ${BASELINE} (${Object.keys(counts).length} files, ${total} waits)`);
  } else {
    const violations = violationsOf(counts, readBaseline(root));
    if (violations.length > 0) {
      violations.push(
        "check-test-waits: wait on a condition or an event instead (until, a rig's wait, expect.poll: test/support/hang-guard.ts), a latch the code opens, or a test clock;" +
          " mark a wait that is the test's point `// wall-clock: <why>`. After lowering a file's count: node scripts/check-test-waits.mjs --update",
      );
    }
    report(violations);
  }
}

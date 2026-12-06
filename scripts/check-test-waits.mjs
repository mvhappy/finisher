// No new wall-clock waits in tests (owner 2026-11-30: no flaky tests). Nearly every flaky test
// of #982–#1026 failed beside other tests under load and passed alone: a sleep stood in for a sync
// point, a deadline shorter than the test's own timeout ran out, or a test asserted how many
// milliseconds something took. Such a wait passes on the machine it was written on and fails on a
// loaded one. A test waits on a condition or an event instead (`apps/finisherd/test/support/jobs.ts`
// `until`, a rig's `wait`, `expect.poll`; their floor is `hang-guard.ts`), syncs on a latch the code
// under test opens (a test hook), or moves a test clock.
//
// A ratchet on the change, not on a stored list: each test file the range changes may have no more
// of these waits than it had where the range starts (the merge base of HEAD and the gate base:
// FIN_GATE_BASE, which land and CI set, else the integration branch, as check-commit-messages.mjs).
// A new test file starts at 0. The working tree is what counts, uncommitted edits included. Waits
// the target already has never fail another branch, so a branch waiting in the queue is not
// rejected for what landed meanwhile.
// A wait that is the point of the test (a timer's own test, a stall the test provokes on purpose)
// says so on its line or the line above: `// wall-clock: <why>`; it is not counted.
// A component test (`.tsx`) also counts Testing Library's waits, which poll against a 1 s real-time
// deadline: `waitFor`, `findBy*`, `findAllBy*`, `waitForElementToBeRemoved`
// (docs/engineering/testing-client.md says what to write instead). So does a `.ts` helper under a
// client package's `test/support`, which a component test calls. Nowhere else: a `.ts` test may
// have a `waitFor` helper of its own that waits on an event.
// Not covered: Rust `#[cfg(test)]` modules inside `src/` (their files are product code too).
import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { range } from "./check-commit-messages.mjs";
import { report, rootArg } from "./walk.mjs";

const TS = /\.(ts|tsx|mts|cts|js|mjs|cjs)$/;
const TS_TEST = /(\.test\.|(^|\/)tests?\/)/;
const RS_TEST = /^crates\/.+\/tests\/.+\.rs$/;
// The one floor of the helpers' waits (what the waits are measured against), and this check's own
// tests, whose waits are strings it counts.
const EXEMPT = new Set(["apps/finisherd/test/support/hang-guard.ts", "scripts/check-test-waits.test.mjs"]);
const MARK = /wall-clock:/;
/** The packages whose tests run on a page (the client test project's own list; the gate's test holds the two equal). */
export const CLIENT_ROOTS = ["packages/ui", "packages/i18n", "packages/client-core", "apps/client", "apps/desktop"];

/** What counts, per language: each pattern's every match on a line that is not a comment. */
export const PATTERNS = {
  ts: [
    /setTimeout\(\s*\w+\s*,\s*[\d_]+\s*\)/g, // `new Promise((r) => setTimeout(r, 20))`: a sleep
    /\b(?:sleep|delay)\(\s*[\d_]+/g, // a sleep helper with a literal duration
    /\bDate\.now\(\)\s*\+/g, // a wall-clock deadline
    /\b(?:Date|performance)\.now\(\)\s*-\s*[\w(]/g, // an elapsed time (a budget or a pace)
    /\bvi\.(?:waitFor|waitUntil)\(/g, // `vi.waitFor`'s 1 s default deadline
  ],
  // What a component test adds to `ts` (below): Testing Library's waits, 1 s of real time each by default.
  tsx: [
    /(?<!\bvi\.)\bwaitFor\(/g, // not `vi.waitFor`, which `ts` counts
    /\bfind(?:All)?By(?:Role|LabelText|PlaceholderText|Text|DisplayValue|AltText|Title|TestId)\(/g,
    /\bwaitForElementToBeRemoved\(/g,
  ],
  rs: [
    /\bsleep\(/g, // `thread::sleep`, `tokio::time::sleep`
    /\bInstant::now\(\)\s*\+/g, // a wall-clock deadline
    /\.elapsed\(\)/g, // an elapsed time (a budget or a deadline loop)
  ],
};

PATTERNS.tsx.unshift(...PATTERNS.ts);

/** Whether `path` is a helper of a client package's component tests: under its `test/support`. */
const isClientSupport = (path) => CLIENT_ROOTS.some((root) => path.startsWith(`${root}/test/support/`));

/**
 * The language of a test file at `path`, or undefined for any other file. `tsx` is a component
 * test's rules: a `.tsx` file, and any helper under a client package's `test/support`.
 */
export function testLanguage(path) {
  if (EXEMPT.has(path)) return undefined;
  if (RS_TEST.test(path)) return "rs";
  if (TS.test(path) && TS_TEST.test(path) && !path.includes("/generated/")) return path.endsWith(".tsx") || isClientSupport(path) ? "tsx" : "ts";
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

const git = (root, args) => spawnSync("git", args, { cwd: root, encoding: "utf8", maxBuffer: 1 << 28 });

/** This gate, by its path in the repository: waits added before it existed are not a change's. */
export const GATE = "scripts/check-test-waits.mjs";

/**
 * `from`, or, when the gate did not exist there yet, the commit that brought it into HEAD's
 * first-parent line (CI's base can be an older push: #228 summed every lane's waits since 30 Nov,
 * all added before the gate landed on 1 Dec). A tree that never had the gate keeps `from`.
 */
export function sinceTheRule(root, from) {
  if (git(root, ["cat-file", "-e", `${from}:${GATE}`]).status === 0) return from;
  const added = git(root, ["log", "--first-parent", "--diff-filter=A", "--format=%H", "HEAD", "--", GATE]).stdout.trim().split("\n").filter(Boolean);
  const start = added.at(-1); // the oldest: the gate's first arrival on this line
  return start && git(root, ["merge-base", "--is-ancestor", from, start]).status === 0 ? start : from;
}

/** The violations of the change from `base` (a commit) to the working tree, or `{ error }`. */
export function violationsSince(root, base) {
  const mb = git(root, ["merge-base", base, "HEAD"]);
  if (mb.status !== 0) return { error: `check-test-waits: no merge base of ${base} and HEAD (a shallow clone? fetch the whole history)` };
  const from = sinceTheRule(root, mb.stdout.trim());
  const changed = git(root, ["diff", "--name-only", "--no-renames", from, "--"]);
  const added = git(root, ["ls-files", "--others", "--exclude-standard"]);
  if (changed.status !== 0 || added.status !== 0) return { error: `check-test-waits: git diff failed: ${changed.stderr}${added.stderr}` };
  const paths = [...new Set([...changed.stdout.split("\n"), ...added.stdout.split("\n")].filter(Boolean))].sort();
  const out = [];
  for (const path of paths) {
    const lang = testLanguage(path);
    if (lang === undefined) continue;
    let now;
    try {
      now = countWaits(readFileSync(join(root, path), "utf8"), lang);
    } catch (e) {
      if (e.code === "ENOENT") continue; // deleted
      throw e;
    }
    const old = git(root, ["show", `${from}:${path}`]);
    const before = old.status === 0 ? countWaits(old.stdout, lang) : 0;
    if (now > before) out.push(`${path}: ${now} wall-clock waits, ${before} before this change`);
  }
  return { violations: out };
}

if (import.meta.url === `file://${process.argv[1]}` || process.argv[1]?.endsWith("check-test-waits.mjs")) {
  const root = rootArg();
  const r = range(root);
  const res = r.error ? { error: `check-test-waits: ${r.error}` } : violationsSince(root, r.base);
  const violations = res.error ? [res.error] : res.violations;
  if (res.violations?.length > 0) {
    violations.push(
      "check-test-waits: wait on a condition or an event instead (until, a rig's wait, expect.poll: test/support/hang-guard.ts), a latch the code opens, or a test clock;" +
        " or mark a wait that is the test's point `// wall-clock: <why>`",
    );
    if (res.violations.some((v) => testLanguage(v.slice(0, v.indexOf(":"))) === "tsx")) {
      violations.push("check-test-waits: in a component test, flush inside act (advance fake timers there, or await there the promise the code returns), then query with getBy* or queryBy* (docs/engineering/testing-client.md)");
    }
  }
  report(violations);
}

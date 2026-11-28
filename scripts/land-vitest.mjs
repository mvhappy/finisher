// The land check's vitest rerun (scripts/land-check.sh): the test files that failed in the
// check's run, run again once, alone, after the parallel test group.
//
//   node scripts/land-vitest.mjs rerun <report.json>
//
// <report.json> is the run's `--reporter=json --outputFile.json=…` report. The failed files run
// again through `pnpm exec vitest run` (LAND_VITEST_CMD overrides the command) with a report of
// their own. It passes only when every one of them passes; each file that passed this time is
// flaky: a FLAKY block in the log names it with the tests that had failed, and $LAND_FLAKY_FILE
// gets one line per test. A run that failed without naming a failed file (a setup error, a
// missing report) has nothing to rerun and fails.
import { spawnSync } from "node:child_process";
import { appendFileSync, existsSync, readFileSync, rmSync } from "node:fs";
import { relative } from "node:path";
import { fileURLToPath } from "node:url";

/** The failed files of a vitest JSON report and the titles of their failed tests. */
export function failedFiles(report, cwd = process.cwd()) {
  return (report.testResults ?? [])
    .filter((r) => r.status === "failed")
    .map((r) => ({
      file: relative(cwd, r.name) || r.name,
      tests: (r.assertionResults ?? []).filter((a) => a.status === "failed").map((a) => a.fullName ?? a.title),
    }));
}

/** The rerun's verdict: files that passed now (flaky, with the tests that had failed) and those that did not. */
export function rerunVerdict(first, second) {
  const again = new Set(second === null ? first.map((f) => f.file) : failedFiles(second).map((f) => f.file));
  // A file the second report does not list ran nothing: not a pass.
  const ran = new Set(second === null ? [] : (second.testResults ?? []).map((r) => relative(process.cwd(), r.name) || r.name));
  const flaky = first.filter((f) => !again.has(f.file) && ran.has(f.file));
  const failed = first.filter((f) => again.has(f.file) || !ran.has(f.file));
  return { flaky, failed };
}

const readReport = (file) => {
  try {
    return JSON.parse(readFileSync(file, "utf8"));
  } catch {
    return null;
  }
};

function rerun(reportFile) {
  const report = existsSync(reportFile) ? readReport(reportFile) : null;
  if (report === null) {
    console.log(`land-vitest: no report at ${reportFile} (vitest ended before writing it): nothing to rerun`);
    return 1;
  }
  const first = failedFiles(report);
  if (first.length === 0) {
    console.log("land-vitest: the run failed but no test file did (a setup or unhandled error): nothing to rerun");
    return 1;
  }
  const again = `${reportFile}.rerun.json`;
  rmSync(again, { force: true });
  const [cmd, ...pre] = (process.env.LAND_VITEST_CMD ?? "pnpm exec vitest").split(" ");
  console.log(`land-vitest: rerunning ${first.length} failed file(s), alone: ${first.map((f) => f.file).join(" ")}`);
  spawnSync(cmd, [...pre, "run", "--passWithNoTests", "--reporter=default", "--reporter=json", `--outputFile.json=${again}`, ...first.map((f) => f.file)], {
    stdio: ["ignore", "inherit", "inherit"],
  });
  const { flaky, failed } = rerunVerdict(first, existsSync(again) ? readReport(again) : null);
  const names = flaky.flatMap((f) => (f.tests.length ? f.tests.map((t) => `${f.file} > ${t}`) : [f.file]));
  for (const f of flaky) {
    console.log(`\nFLAKY: ${f.file}\n  failed beside the other tests, passed when rerun alone${f.tests.map((t) => `\n  - ${t}`).join("")}`);
  }
  for (const f of failed) console.log(`land-vitest: FAILED again ${f.file}${f.tests.length ? ` (${f.tests.join("; ")})` : ""}`);
  if (process.env.LAND_FLAKY_FILE) appendFileSync(process.env.LAND_FLAKY_FILE, names.map((n) => `${n}\n`).join(""));
  console.log(`land-vitest: rerun: ${flaky.length} file(s) passed (flaky), ${failed.length} failed again`);
  return failed.length ? 1 : 0;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [cmd, file] = process.argv.slice(2);
  if (cmd === "rerun" && file) process.exitCode = rerun(file);
  else {
    console.error("usage: land-vitest.mjs rerun <report.json>");
    process.exitCode = 2;
  }
}

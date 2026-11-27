import { test } from "node:test";
import assert from "node:assert/strict";
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { fixtureRoot, runGate } from "./gate-helpers.mjs";
import { REQUIRED_SHELLS, ROW_TESTS, TASK2_STEPS, reportFindings, staticFindings } from "./check-client-gates.mjs";

const CLIENT_PATH = "packages/preview/harness/specs/client-path.spec.ts";
const SKEW = "packages/preview/harness/specs/skew.spec.ts";
const STEPS_FILE = "packages/preview/harness/gate-steps.json";
const STEPS = [...TASK2_STEPS];
const ROWS = Object.values(ROW_TESTS).flat();

const clientPathSpec = (steps = STEPS, extra = "") =>
  `const STEP = {\n${steps.map((s) => `  async ${s}(ctx) {},`).join("\n")}\n};\n` +
  `test.describe("client path", () => {\n  test("client_path_stage1", async () => {});\n});\n${extra}`;
const skewSpec = (rows = ROWS, extra = "") => `test.describe("skew", () => {\n${rows.map((r) => `  test("${r}", async () => {});`).join("\n")}\n});\n${extra}`;

const job = ({ env = { FIN_REQUIRE_BROWSER: "1", FIN_REQUIRE_BROWSER_GPU: "1" }, run = "pnpm --filter @finisher/preview harness client-path skew", report = true } = {}) =>
  [
    "name: preview",
    "on: [push]",
    "jobs:",
    "  preview:",
    "    runs-on: ubuntu-24.04",
    "    env:",
    ...Object.entries(env).map(([k, v]) => `      ${k}: "${v}"`),
    "    steps:",
    "      - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1",
    "      - name: The client-path and skew runs",
    `        run: ${run}`,
    ...(report ? ["      - name: Every gate step and row ran and passed", "        run: node scripts/check-client-gates.mjs --report results.json"] : []),
    "",
  ].join("\n");

const tree = (o = {}) => ({
  [CLIENT_PATH]: o.clientPath ?? clientPathSpec(),
  [SKEW]: o.skew ?? skewSpec(),
  [STEPS_FILE]: JSON.stringify({ "specs/client-path.spec.ts": o.steps ?? STEPS }),
  ".github/workflows/preview.yml": o.workflow ?? job(),
});

/** A Playwright JSON report: the client-path test with its steps and every row, in each shell. */
function playwrightReport({ shells = REQUIRED_SHELLS, steps = STEPS, rows = ROWS, status = () => "passed" } = {}) {
  const spec = (file, title, stepTitles = []) => ({
    title,
    file,
    ok: true,
    tests: shells.map((projectName) => {
      const s = status(title, projectName);
      return {
        projectName,
        status: s === "passed" ? "expected" : s === "skipped" ? "skipped" : "unexpected",
        results: [{ status: s, steps: stepTitles.map((t) => ({ title: t, steps: [] })) }],
      };
    }),
  });
  return {
    suites: [
      { title: "client-path.spec.ts", file: "client-path.spec.ts", specs: [], suites: [{ title: "client path", specs: [spec("client-path.spec.ts", "client_path_stage1", steps)], suites: [] }] },
      { title: "skew.spec.ts", file: "skew.spec.ts", specs: [], suites: [{ title: "skew", specs: rows.map((r) => spec("skew.spec.ts", r)), suites: [] }] },
    ],
  };
}

test("a complete tree and a clean report pass", () => {
  assert.deepEqual(staticFindings(fixtureRoot(tree())), []);
  assert.deepEqual(reportFindings(playwrightReport(), { steps: { "specs/client-path.spec.ts": STEPS } }), []);
});

test("skipped_row_fails", () => {
  for (const extra of ['test.skip("s9_extra", async () => {});', 'test.fixme("s9_extra", async () => {});', 'test.only("s9_extra", async () => {});', "test.describe.only('x', () => {});"]) {
    const found = staticFindings(fixtureRoot(tree({ skew: skewSpec(ROWS, extra) })));
    assert.ok(found.some((f) => f.startsWith("CLIENT_GATES") && f.includes(SKEW)), `${extra}: ${found}`);
  }
  // A comment that names test.skip is not a skip.
  assert.deepEqual(staticFindings(fixtureRoot(tree({ skew: skewSpec(ROWS, "// nothing here calls test.skip\n") }))), []);
  // A row of Task 6's table that the spec lacks.
  const found = staticFindings(fixtureRoot(tree({ skew: skewSpec(ROWS.filter((r) => r !== "s4_protocol_outside_range")) })));
  assert.ok(found.some((f) => f.includes("s4_protocol_outside_range")), String(found));
  // A missing spec file.
  const root = fixtureRoot(tree());
  writeFileSync(join(root, SKEW), "");
  assert.ok(staticFindings(root).some((f) => f.includes(SKEW)));
});

test("missing_step_fails", () => {
  // A step of gate-steps.json the spec does not implement.
  const found = staticFindings(fixtureRoot(tree({ clientPath: clientPathSpec(STEPS.filter((s) => s !== "resync")) })));
  assert.ok(found.some((f) => f.includes('"resync"')), String(found));
  // A step of Task 2's list dropped from gate-steps.json.
  const dropped = staticFindings(fixtureRoot(tree({ steps: STEPS.filter((s) => s !== "frame") })));
  assert.ok(dropped.some((f) => f.includes('"frame"') && f.includes(STEPS_FILE)), String(dropped));
  // A step that ran in no shell's report.
  const r = reportFindings(playwrightReport({ steps: STEPS.filter((s) => s !== "state") }), { steps: { "specs/client-path.spec.ts": STEPS } });
  assert.equal(r.filter((f) => f.includes('"state"')).length, REQUIRED_SHELLS.length, String(r));
});

test("workflow_without_require_fails", () => {
  for (const workflow of [
    job({ env: { FIN_REQUIRE_BROWSER: "1" } }),
    job({ env: { FIN_REQUIRE_BROWSER_GPU: "1" } }),
    job({ env: { FIN_REQUIRE_BROWSER: "0", FIN_REQUIRE_BROWSER_GPU: "1" } }),
    job({ run: "pnpm --filter @finisher/preview harness client-path" }),
    job({ report: false }),
    job().replace("        run: pnpm --filter", "        # run: pnpm --filter"),
  ]) {
    const found = staticFindings(fixtureRoot(tree({ workflow })));
    assert.ok(found.some((f) => f.includes("no workflow job")), `${workflow}\n=> ${found}`);
  }
  // The variables on the step that runs the specs count as the job's.
  const stepEnv = job({ env: { FIN_GPU: "software" } }).replace(
    "        run: pnpm --filter @finisher/preview harness client-path skew",
    '        run: pnpm --filter @finisher/preview harness client-path skew\n        env:\n          FIN_REQUIRE_BROWSER: "1"\n          FIN_REQUIRE_BROWSER_GPU: "1"',
  );
  assert.deepEqual(staticFindings(fixtureRoot(tree({ workflow: stepEnv }))), []);
  // ...but not those of another step.
  const otherStep = stepEnv.replace("      - name: Every gate step", '      - name: x\n        run: "true"\n        env:\n          FIN_X: "1"\n      - name: Every gate step');
  assert.deepEqual(staticFindings(fixtureRoot(tree({ workflow: otherStep }))), []);
  const wrongStep = job({ env: { FIN_GPU: "software" } }).replace(
    "      - name: Every gate step",
    '      - name: x\n        run: "true"\n        env:\n          FIN_REQUIRE_BROWSER: "1"\n          FIN_REQUIRE_BROWSER_GPU: "1"\n      - name: Every gate step',
  );
  assert.ok(staticFindings(fixtureRoot(tree({ workflow: wrongStep }))).some((f) => f.includes("no workflow job")));
});

test("runtime_skip_in_report_fails", () => {
  const steps = { "specs/client-path.spec.ts": STEPS };
  // The open-codecs shell skipped at run time (`testInfo.skip` in fixtures.ts).
  const skipped = reportFindings(playwrightReport({ status: (_t, shell) => (shell === "electron-open-codecs" ? "skipped" : "passed") }), { steps });
  assert.ok(skipped.length > 0 && skipped.every((f) => f.includes("electron-open-codecs")), String(skipped));
  assert.ok(skipped.some((f) => f.includes("skipped")), String(skipped));
  // A test outside the gate list that skipped still fails the Linux job.
  const extra = playwrightReport({ rows: [...ROWS, "s5_ahead_additive_reads_and_follows"], status: (t) => (t.startsWith("s5_") ? "skipped" : "passed") });
  assert.ok(reportFindings(extra, { steps }).some((f) => f.includes("s5_ahead_additive_reads_and_follows")));
  // A failed row.
  const failed = reportFindings(playwrightReport({ status: (t) => (t === "s3_server_unharmed" ? "failed" : "passed") }), { steps });
  assert.equal(failed.filter((f) => f.includes("s3_server_unharmed")).length, REQUIRED_SHELLS.length);
});

test("row_missing_from_report_fails", () => {
  const steps = { "specs/client-path.spec.ts": STEPS };
  const r = reportFindings(playwrightReport({ rows: ROWS.filter((t) => t !== "s1_real_previous_client") }), { steps });
  assert.equal(r.filter((f) => f.includes("s1_real_previous_client")).length, REQUIRED_SHELLS.length, String(r));
  // A shell that ran nothing.
  const one = reportFindings(playwrightReport({ shells: ["chromium"] }), { steps });
  for (const shell of REQUIRED_SHELLS.filter((s) => s !== "chromium")) assert.ok(one.some((f) => f.includes(shell)), String(one));
});

test("the CLI reads a report file and exits non-zero on a finding", () => {
  const root = fixtureRoot(tree());
  const good = join(root, "good.json");
  writeFileSync(good, JSON.stringify(playwrightReport()));
  const pass = runGate("./check-client-gates.mjs", ["--root", root, "--report", good]);
  assert.equal(pass.code, 0, pass.out);
  const bad = join(root, "bad.json");
  writeFileSync(bad, JSON.stringify(playwrightReport({ rows: [] })));
  const fail = runGate("./check-client-gates.mjs", ["--root", root, "--report", bad]);
  assert.notEqual(fail.code, 0);
  assert.match(fail.out, /CLIENT_GATES/);
  // Without --report only the static half runs.
  assert.equal(runGate("./check-client-gates.mjs", ["--root", root]).code, 0);
});

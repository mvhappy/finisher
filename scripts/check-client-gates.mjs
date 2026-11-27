// The client-path and skew runs are gates (arch D49, #317, client-gates plan Task 7).
//
// Static half (`pnpm gates`): both spec files exist and neither skips (`test.skip`, `test.fixme`,
// any `.only`, outside comments); the client-path spec implements every step of
// `packages/preview/harness/gate-steps.json`, which keeps Task 2's eight; the skew spec keeps a
// named test for each row S1-S4 of Task 6's table; and some job of `.github/workflows/*.yml` runs
// both specs with `FIN_REQUIRE_BROWSER=1` and `FIN_REQUIRE_BROWSER_GPU=1` (on the job or on that
// step) and checks their report with this script's `--report`.
//
// The job may not be switched off (`if: false`, `continue-on-error: true` on it or on those two
// steps) or retried (`--retries` there, `retries` above 0 in `harness/playwright.config.ts`), and
// that config's projects are exactly REQUIRED_SHELLS.
//
// Run half (`--report <file>`, Playwright's JSON report of that job): a name only proves a test
// exists, not that it ran (`fixtures.ts` skips a shell at run time). Every step of
// gate-steps.json ran without error in a passed test of its spec, and every row test passed, in
// each required shell; no result of the report is skipped, failed or flaky.
//
// Later plans add a step to gate-steps.json, not here. Findings: `CLIENT_GATES <where>: ...`.
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { basename, join } from "node:path";
import { fileURLToPath } from "node:url";
import { report, rootArg } from "./walk.mjs";

export const HARNESS = "packages/preview/harness";
export const STEPS_FILE = `${HARNESS}/gate-steps.json`;
export const CLIENT_PATH = `${HARNESS}/specs/client-path.spec.ts`;
export const SKEW = `${HARNESS}/specs/skew.spec.ts`;
export const CONFIG = `${HARNESS}/playwright.config.ts`;
/** Task 2's steps: gate-steps.json may add names, never drop these. */
export const TASK2_STEPS = Object.freeze(["connect", "open", "subscribe", "edit", "state", "frame", "resync", "close"]);
/** Task 6's rows, by the tests that carry them. */
export const ROW_TESTS = Object.freeze({
  S1: ["s1_real_previous_client"],
  S2: ["s2_additive_keeps_working", "s2_partial_after_unknown_op"],
  S3: ["s3_breaking_is_update_needed_once", "s3_server_unharmed"],
  S4: ["s4_protocol_outside_range"],
});
/** The projects of `harness/playwright.config.ts`, all required on the Linux job (the static half
 * holds the config to exactly these, so a new shell is added here on purpose). */
export const REQUIRED_SHELLS = Object.freeze(["chromium", "electron", "electron-open-codecs"]);
export const REQUIRE_VARS = Object.freeze(["FIN_REQUIRE_BROWSER", "FIN_REQUIRE_BROWSER_GPU"]);

const finding = (where, what) => `CLIENT_GATES ${where}: ${what}`;
const escape = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/** Source without its comments (a `//` only after whitespace or at a line's start: no URLs). */
const uncommented = (src) => src.replace(/\/\*[\s\S]*?\*\//g, "").replace(/(^|\s)\/\/.*$/gm, "$1");

function readSpec(root, path, out) {
  const full = join(root, path);
  const text = existsSync(full) ? readFileSync(full, "utf8") : "";
  if (!text.trim()) {
    out.push(finding(path, "the spec file is missing or empty"));
    return null;
  }
  const code = uncommented(text);
  for (const m of code.matchAll(/\.(skip|fixme|only)\b/g)) out.push(finding(path, `\`.${m[1]}\` makes a gate test optional; a gate never skips`));
  return code;
}

/** The step lists of gate-steps.json, by spec path (`specs/...`), or null with a finding. */
export function readSteps(root, out = []) {
  try {
    return JSON.parse(readFileSync(join(root, STEPS_FILE), "utf8"));
  } catch (e) {
    out.push(finding(STEPS_FILE, `unreadable: ${e.message}`));
    return null;
  }
}

/** Whether a workflow job runs both specs with the REQUIRE variables and checks their report. */
export function gateJobs(text) {
  const lines = text.split("\n").filter((l) => !/^\s*#/.test(l));
  const indent = (l) => l.length - l.trimStart().length;
  const at = lines.findIndex((l) => /^jobs:\s*$/.test(l));
  if (at === -1) return [];
  const jobs = [];
  let cur = null;
  for (const l of lines.slice(at + 1)) {
    if (!l.trim()) continue;
    if (indent(l) === 0) break;
    if (indent(l) === 2 && /^\s*[\w-]+:\s*$/.test(l)) jobs.push((cur = { name: l.trim().slice(0, -1), lines: [] }));
    else cur?.lines.push(l);
  }
  const required = (envLines) => REQUIRE_VARS.every((v) => envLines.some((l) => new RegExp(`^\\s*${v}:\\s*(["']?)1\\1\\s*(#.*)?$`).test(l)));
  const envOf = (block, base) => {
    const i = block.findIndex((l) => indent(l) === base && /^\s*(- )?env:\s*$/.test(l.replace(/^(\s*)- /, "$1  ")));
    if (i === -1) return [];
    const out = [];
    for (const l of block.slice(i + 1)) {
      if (indent(l) <= base) break;
      out.push(l);
    }
    return out;
  };
  // A job or step that cannot fail the run, or never runs, is no gate.
  const disabled = (block) => block.some((l) => /^\s*if:\s*(false|\$\{\{\s*false\s*\}\})\s*(#.*)?$/.test(l) || /^\s*continue-on-error:\s*true\s*(#.*)?$/.test(l));
  const passing = [];
  for (const job of jobs) {
    const s = job.lines.findIndex((l) => indent(l) === 4 && /^\s*steps:\s*$/.test(l));
    if (s === -1) continue;
    const head = job.lines.slice(0, s);
    if (disabled(head)) continue;
    const jobEnv = required(envOf(head, 4));
    const steps = [];
    const itemIndent = indent(job.lines.slice(s + 1).find((l) => /^\s*- /.test(l)) ?? "");
    for (const l of job.lines.slice(s + 1)) {
      if (indent(l) === itemIndent && /^\s*- /.test(l)) steps.push([l.replace(/^(\s*)- /, "$1  ")]);
      else steps.at(-1)?.push(l);
    }
    const runOf = (step) => step.filter((l) => !/^\s*(name|uses|if|id):/.test(l)).join("\n");
    const runsSpecs = steps.some((st) => {
      const run = runOf(st);
      if (disabled(st) || /--retries\b/.test(run)) return false;
      return /\brun:/.test(run) && /\bharness\b|playwright\s+test/.test(run) && /\bclient-path\b/.test(run) && /\bskew\b/.test(run) && (jobEnv || required(envOf(st, itemIndent + 2)));
    });
    const checksReport = steps.some((st) => !disabled(st) && /check-client-gates\.mjs\b[^\n]*--report\b/.test(runOf(st)));
    if (runsSpecs && checksReport) passing.push(job.name);
  }
  return passing;
}

/** The static half: the spec files, the step list and a workflow job that runs them as gates. */
export function staticFindings(root) {
  const out = [];
  const steps = readSteps(root, out);
  const cp = readSpec(root, CLIENT_PATH, out);
  const skew = readSpec(root, SKEW, out);
  const cpSteps = steps?.["specs/client-path.spec.ts"];
  if (steps && !Array.isArray(cpSteps)) out.push(finding(STEPS_FILE, 'no step list for "specs/client-path.spec.ts"'));
  if (Array.isArray(cpSteps)) {
    for (const s of TASK2_STEPS) if (!cpSteps.includes(s)) out.push(finding(STEPS_FILE, `Task 2's step "${s}" is missing`));
  }
  for (const [spec, names] of Object.entries(steps ?? {})) {
    const path = `${HARNESS}/${spec}`;
    const code = path === CLIENT_PATH ? cp : path === SKEW ? skew : readSpec(root, path, out);
    if (code === null || !Array.isArray(names)) continue;
    for (const n of names) {
      const e = escape(n);
      if (!new RegExp(`(^|[\\s{,])(async\\s+)?${e}\\s*\\(|(^|[\\s{,])(["']?)${e}\\4\\s*:`, "m").test(code)) out.push(finding(path, `implements no step "${n}" of gate-steps.json`));
    }
  }
  if (skew !== null) {
    for (const [row, tests] of Object.entries(ROW_TESTS)) {
      for (const t of tests) if (!new RegExp(`\\btest\\(\\s*(["'\`])${escape(t)}\\1`).test(skew)) out.push(finding(SKEW, `row ${row}: no test "${t}"`));
    }
  }
  const cfgPath = join(root, CONFIG);
  const cfg = existsSync(cfgPath) ? uncommented(readFileSync(cfgPath, "utf8")) : null;
  if (cfg === null) out.push(finding(CONFIG, "missing"));
  else {
    const at = cfg.indexOf("projects:");
    const names = at === -1 ? [] : [...cfg.slice(at).matchAll(/\bname:\s*["'`]([^"'`]+)["'`]/g)].map((m) => m[1]);
    const want = [...REQUIRED_SHELLS].sort().join(", ");
    if ([...names].sort().join(", ") !== want) out.push(finding(CONFIG, `projects are [${names.join(", ")}], REQUIRED_SHELLS of check-client-gates.mjs [${want}]: change both on purpose`));
    for (const m of cfg.matchAll(/\bretries:\s*(\d+)/g)) if (Number(m[1]) > 0) out.push(finding(CONFIG, `retries: ${m[1]}; a gate test that passes only on a retry is flaky, not passed`));
  }
  const dir = join(root, ".github/workflows");
  const files = existsSync(dir) ? readdirSync(dir).filter((f) => /\.ya?ml$/.test(f)) : [];
  if (!files.some((f) => gateJobs(readFileSync(join(dir, f), "utf8")).length > 0))
    out.push(
      finding(".github/workflows", `no workflow job runs both specs (client-path, skew) with ${REQUIRE_VARS.map((v) => `${v}=1`).join(" and ")} and checks their report with \`check-client-gates.mjs --report\``),
    );
  return out;
}

/** Every test of a Playwright JSON report: file (basename), title, shell, last result, step titles. */
export function reportedTests(rep) {
  const out = [];
  const stepsOf = (steps = []) => steps.flatMap((s) => [{ title: s.title, error: s.error !== undefined }, ...stepsOf(s.steps)]);
  const walkSuite = (suite) => {
    for (const spec of suite.specs ?? []) {
      for (const t of spec.tests ?? []) {
        const results = t.results ?? [];
        const last = results.at(-1);
        out.push({
          file: basename(spec.file ?? suite.file ?? ""),
          title: spec.title,
          shell: t.projectName,
          status: last?.status ?? (t.status === "skipped" ? "skipped" : "missing"),
          outcome: t.status,
          skipped: t.status === "skipped" || results.some((r) => r.status === "skipped"),
          steps: stepsOf(last?.steps),
        });
      }
    }
    for (const s of suite.suites ?? []) walkSuite(s);
  };
  for (const s of rep.suites ?? []) walkSuite(s);
  return out;
}

/** The run half: every gate step and row ran and passed in each required shell, nothing skipped. */
export function reportFindings(rep, { steps, shells = REQUIRED_SHELLS, rows = ROW_TESTS }) {
  const out = [];
  const tests = reportedTests(rep);
  for (const t of tests) {
    const where = `${t.file} "${t.title}" [${t.shell}]`;
    if (t.skipped) out.push(finding(where, "skipped at run time; the gate job runs every test"));
    else if (t.outcome === "flaky") out.push(finding(where, "flaky: failed, then passed on a retry"));
    else if (t.status !== "passed" || t.outcome !== "expected") out.push(finding(where, `${t.status} (${t.outcome})`));
  }
  for (const shell of shells) {
    const here = tests.filter((t) => t.shell === shell);
    for (const [row, names] of Object.entries(rows)) {
      for (const name of names) {
        const t = here.find((x) => x.title === name && x.file === basename(SKEW));
        if (!t) out.push(finding(`row ${row} "${name}" [${shell}]`, "did not run"));
      }
    }
    for (const [spec, names] of Object.entries(steps)) {
      const passed = here.filter((t) => t.file === basename(spec) && t.status === "passed" && t.outcome === "expected" && !t.skipped);
      for (const n of names) {
        if (!passed.some((t) => t.steps.some((s) => s.title === n && !s.error))) out.push(finding(`${basename(spec)} step "${n}" [${shell}]`, "did not run and pass"));
      }
    }
  }
  return out;
}

function arg(argv, flag) {
  const i = argv.indexOf(flag);
  return i === -1 ? undefined : argv[i + 1];
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const root = rootArg();
  const out = staticFindings(root);
  const file = arg(process.argv, "--report");
  if (file !== undefined) {
    const steps = readSteps(root, out);
    try {
      out.push(...reportFindings(JSON.parse(readFileSync(file, "utf8")), { steps: steps ?? {} }));
    } catch (e) {
      out.push(finding(file, `unreadable report: ${e.message}`));
    }
  }
  report(out);
}

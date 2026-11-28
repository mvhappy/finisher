// Blame by plan for the merge queue (land-runner): when a batch's check fails, which entries can
// have caused it.
//
//   node scripts/land-blame.mjs failures <results dir> --rc <check exit> [--vitest-report <file>] [--out <file>]
//   node scripts/land-blame.mjs suspects --failures <file> --plan <entry>=<plan.json>…
//
// `failures` is land-check.sh's failure summary ($LAND_FAILURES_OUT), from its results dir (each
// step's <id>.name, .rc and .failed; the rc and failed list are the rerun's when the step was
// rerun, so only what still failed counts): `{steps, rustCrates, vitestFiles, other}`. `other`
// means a failure no test names: a non-test step (gates, clippy, a build, the golden check, tree
// clean, the doc tests…), a test step that failed without naming a test (a build error under
// nextest, a vitest error outside any test file), a step that never ended, or a failed check whose
// steps all passed.
// `suspects` reads that summary and each entry's own plan (`land-plan.mjs --json` of that entry's
// diff alone) and prints the suspects, one per line, in the order given; why each is one goes to
// stderr. An entry is a suspect when its plan selects a failed crate or one of its vitest dirs
// holds a failed test file. When the summary is `other`, names nothing, or names a failure no
// entry's plan selects (the integration branch red on its own), every entry is printed and it
// exits 3: the runner retries them one at a time. Exit 2: unreadable input.
import { existsSync, readdirSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { SEPARATE_LINES } from "./land-plan.mjs";
import { unpinned } from "./land-vitest.mjs";

export const EMPTY = Object.freeze({ steps: [], rustCrates: [], vitestFiles: [], other: false });
const RUST_STEP = "rust tests";
const VITEST_STEP = "vitest";
/** CI's separate lines of one crate (land-plan.mjs's `rust <crate>` steps). */
const crateLine = (name) => (name.startsWith("rust ") && name.slice(5) in SEPARATE_LINES ? name.slice(5) : null);

/** The crate of a failed-test line: `<crate> <src>` (binary runner) or `<crate>[::<target>] <test>` (nextest). */
export const crateOf = (line) => line.trim().split(/\s+/)[0].split("::")[0];

const read = (file) => (existsSync(file) ? readFileSync(file, "utf8") : null);
const lines = (text) => (text ?? "").split("\n").map((l) => l.trim()).filter(Boolean);

/** The failure summary of a land-check results dir; `rc` the check's exit status. */
export function failuresOf(dir, { rc, vitestReport } = {}) {
  const ids = readdirSync(dir).filter((f) => f.endsWith(".name")).map((f) => f.slice(0, -5)).sort();
  const steps = [];
  const crates = new Set();
  const files = new Set();
  let other = false;
  for (const id of ids) {
    const name = read(join(dir, `${id}.name`)).trim();
    const status = read(join(dir, `${id}.rc`));
    if (status !== null && status.trim() === "0") continue;
    steps.push(name);
    if (status === null) other = true; // it never ended (the check was killed): nothing is sure
    const failed = lines(read(join(dir, `${id}.failed`)));
    const crate = crateLine(name);
    if (crate) crates.add(crate);
    else if (name === RUST_STEP && failed.length) for (const l of failed) crates.add(crateOf(l));
    else if (name === VITEST_STEP && failed.length) {
      for (const l of failed) files.add(l.split(" > ")[0]);
      const logs = vitestReport ? [`${vitestReport}.log`, `${vitestReport}.rerun.json.log`] : [];
      if (logs.some((f) => unpinned(read(f) ?? ""))) other = true;
    } else other = true;
  }
  if (rc !== undefined && Number(rc) !== 0 && steps.length === 0) other = true;
  return { steps, rustCrates: [...crates].sort(), vitestFiles: [...files].sort(), other };
}

const underDir = (file, dir) => dir === "." || dir === "" || file.startsWith(dir.endsWith("/") ? dir : `${dir}/`);

/**
 * The suspects of a failure summary among `plans` ({entry → plan}, in queue order): {suspects,
 * why: {entry → reason}, fallback: null or why every entry is one}.
 */
export function suspects(failures, plans) {
  const entries = Object.keys(plans);
  const all = (fallback) => ({ suspects: entries, why: {}, fallback });
  if (failures.other) return all(`a non-test step failed or a failure names no test (${failures.steps.join(", ") || "no step"})`);
  if (failures.rustCrates.length === 0 && failures.vitestFiles.length === 0) return all("the failure summary names no failed crate or test file");
  const why = {};
  const hit = (e, what) => (why[e] ??= []).push(what);
  for (const crate of failures.rustCrates) {
    const own = entries.filter((e) => (plans[e].crates ?? []).includes(crate));
    if (own.length === 0) return all(`${crate} is in no entry's plan`);
    for (const e of own) hit(e, crate);
  }
  for (const file of failures.vitestFiles) {
    const own = entries.filter((e) => (plans[e].vitestDirs ?? []).some((d) => underDir(file, d)));
    if (own.length === 0) return all(`${file} is in no entry's plan`);
    for (const e of own) hit(e, file);
  }
  const out = entries.filter((e) => why[e]);
  return { suspects: out, why: Object.fromEntries(out.map((e) => [e, `its plan selects ${why[e].join(", ")}`])), fallback: null };
}

function values(argv, name) {
  const out = [];
  for (let i = 0; i < argv.length; i++) if (argv[i] === name) out.push(argv[++i]);
  return out;
}

function main(argv) {
  const [cmd, ...rest] = argv;
  if (cmd === "failures" && rest[0]) {
    const f = failuresOf(rest[0], { rc: values(rest, "--rc")[0], vitestReport: values(rest, "--vitest-report")[0] });
    const out = values(rest, "--out")[0];
    const text = `${JSON.stringify(f)}\n`;
    if (!out) return process.stdout.write(text), 0;
    // Atomic: a check killed while writing it leaves no half a summary for the runner to read.
    writeFileSync(`${out}.tmp`, text);
    renameSync(`${out}.tmp`, out);
    return 0;
  }
  if (cmd === "suspects") {
    const failures = JSON.parse(readFileSync(values(rest, "--failures")[0], "utf8"));
    const plans = {};
    for (const p of values(rest, "--plan")) {
      const at = p.indexOf("=");
      if (at < 1) throw new Error(`--plan ${p}: expected <entry>=<plan.json>`);
      plans[p.slice(0, at)] = JSON.parse(readFileSync(p.slice(at + 1), "utf8"));
    }
    if (Object.keys(plans).length === 0) throw new Error("suspects: no --plan given");
    const s = suspects(failures, plans);
    if (s.fallback) console.error(`land-blame: fall back to one at a time: ${s.fallback}`);
    for (const e of s.suspects) if (s.why[e]) console.error(`land-blame: ${e}: ${s.why[e]}`);
    process.stdout.write(s.suspects.map((e) => `${e}\n`).join(""));
    return s.fallback ? 3 : 0;
  }
  console.error("usage: land-blame.mjs failures <results dir> --rc <n> [--vitest-report <file>] [--out <file>] | suspects --failures <file> --plan <entry>=<plan.json>…");
  return 2;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  try {
    process.exitCode = main(process.argv.slice(2));
  } catch (e) {
    console.error(`land-blame: ${e.message}`);
    process.exitCode = 2;
  }
}

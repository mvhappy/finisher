// The land check's Rust tests through cargo-nextest (scripts/land-rust-tests.mjs picks it when it
// is installed; LAND_RUST_RUNNER=cargo keeps the plain binary runner, CI's `cargo test` way).
//
// `build` also writes nextest's reuse-build metadata (binaries-metadata, cargo metadata), so `run`
// and `rerun` pass it and invoke no cargo build in the test group, beside vitest's binaries.
// `run` is `cargo nextest run --release --no-fail-fast --profile land -E 'package(a) | …'`: the
// selection is a filterset, never `-p`, so cargo resolves features over every default member, its
// build is the one `land-rust-tests.mjs build` already made (a no-op), and nextest runs those
// binaries, each test in its own process, many at once, through .cargo/config.toml's runner. The
// `land` profile (.config/nextest.toml) is the default one plus a JUnit report, from which the
// failed tests are recorded as (binary id, test name). Only a run that failed with nextest's code
// for failed tests (100) and pinned every failure on a named <failure> case may be rerun; any other
// exit, no report, an <error> case or an error outside the cases fails for good (rerunRefusal).
// `rerun` runs exactly those, one at a time
// (`-j 1`), and passes only when nextest exits 0 and each of them passed. Doc tests are not
// nextest's: the plan's "doc tests" step runs them. Failed tests are also written to
// $LAND_FAILED_FILE (land-check.sh lists them at the end of its output).
import { spawnSync } from "node:child_process";
import { appendFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

/** The nextest profile the check runs (.config/nextest.toml) and its JUnit report. */
export const PROFILE = "land";
export const junitPath = (targetDir) => join(targetDir, "nextest", PROFILE, "junit.xml");

/** Whether `cargo nextest` runs here. */
export function hasNextest(run = spawnSync) {
  const r = run("cargo", ["nextest", "--version"], { encoding: "utf8" });
  return r.status === 0;
}

/** Which runner `run` uses: nextest when installed, unless LAND_RUST_RUNNER=cargo; with
 * LAND_RUST_RUNNER=nextest a missing nextest is the machine's fault ("none"). */
export function runnerChoice(env, installed) {
  if (env.LAND_RUST_RUNNER === "cargo") return { runner: "cargo" };
  if (env.LAND_RUST_RUNNER === "nextest" && !installed()) return { runner: "none", note: `land-check: cargo-nextest not found on PATH (${env.PATH}): the queue machine's environment is broken, not this branch` };
  if (!installed()) return { runner: "cargo", note: "land-rust-tests: cargo-nextest is not installed: running the test binaries directly (LAND_RUST_RUNNER=cargo)" };
  return { runner: "nextest" };
}

/** A filterset matcher's text, its special characters escaped. */
const lit = (s) => s.replace(/[\\(),]/g, (c) => `\\${c}`);

/** The selection: every test of the named crates. */
export const selection = (crates) => crates.map((c) => `package(${lit(c)})`).join(" | ");

/** The rerun's filter: exactly the failed (binary id, test name) pairs. */
export const rerunFilter = (failed) => failed.map((f) => `(binary_id(=${lit(f.binaryId)}) & test(=${lit(f.name)}))`).join(" | ");

/** nextest keeps its store (the JUnit report) under the workspace's `target/` unless told
 * otherwise: a tool config puts it in the target dir, never inside the checkout (AGENTS.md). */
export const toolConfigPath = (targetDir) => join(targetDir, "land-nextest-tool.toml");
export function writeToolConfig(targetDir) {
  mkdirSync(targetDir, { recursive: true });
  writeFileSync(toolConfigPath(targetDir), `[store]\ndir = ${JSON.stringify(join(targetDir, "nextest"))}\n`);
}

/** The reuse-build metadata `build` writes (nextest's binaries list and cargo's metadata): with
 * them, `run` and `rerun` invoke no cargo build while vitest spawns target/release binaries. */
export const reusePaths = (targetDir) => ({ binaries: join(targetDir, "land-nextest-binaries.json"), cargo: join(targetDir, "land-nextest-cargo.json") });

/** Writes the reuse-build metadata after the default members' build; false when it could not. */
export function writeReuseMetadata(targetDir, { root, spawn = spawnSync } = {}) {
  const p = reusePaths(targetDir);
  for (const f of Object.values(p)) rmSync(f, { force: true });
  const opts = { cwd: root, encoding: "utf8", maxBuffer: 1 << 30, stdio: ["ignore", "pipe", "inherit"] };
  const list = spawn("cargo", ["nextest", "list", "--release", "--list-type", "binaries-only", "--message-format", "json"], opts);
  const meta = spawn("cargo", ["metadata", "--format-version", "1", "--all-features", "--no-deps"], opts);
  if (list.status !== 0 || meta.status !== 0) return false;
  writeFileSync(p.binaries, list.stdout);
  writeFileSync(p.cargo, meta.stdout);
  return true;
}

/**
 * `cargo nextest run` arguments for a filter. Both: no retries whatever NEXTEST_RETRIES says (the
 * check's own rerun is its only retry). `run`: an empty selection warns, as `cargo test` passes;
 * the rerun (serial) is strict. With the reuse metadata, no cargo build options and no build.
 */
export const nextestArgs = (expr, { serial = false, targetDir, reuse = false } = {}) => {
  const p = targetDir ? reusePaths(targetDir) : null;
  return [
    "nextest", "run",
    ...(reuse && p ? ["--binaries-metadata", p.binaries, "--cargo-metadata", p.cargo] : ["--release"]),
    "--no-fail-fast", "--profile", PROFILE, "--retries", "0",
    ...(serial ? ["-j", "1"] : ["--no-tests=warn"]),
    ...(targetDir ? ["--tool-config-file", `land-check:${toolConfigPath(targetDir)}`] : []), "-E", expr,
  ];
};
const haveReuse = (targetDir) => Object.values(reusePaths(targetDir)).every((f) => existsSync(f));

/** Writes the failed tests' names to $LAND_FAILED_FILE (land-check.sh's closing block). */
export function recordFailed(names, env = process.env) {
  if (env.LAND_FAILED_FILE) writeFileSync(env.LAND_FAILED_FILE, names.map((n) => `${n}\n`).join(""));
}

const unxml = (s) => s.replace(/&quot;/g, '"').replace(/&apos;/g, "'").replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&amp;/g, "&");

/** The test cases of a nextest JUnit report: [{binaryId, name, ok}] (a <failure> or <error> fails). */
export function parseJunit(xml) {
  const out = [];
  for (const m of xml.matchAll(/<testcase\b([^>]*?)(\/>|>([\s\S]*?)<\/testcase>)/g)) {
    const attr = (k) => {
      const a = new RegExp(`\\b${k}="([^"]*)"`).exec(m[1]);
      return a ? unxml(a[1]) : undefined;
    };
    const body = m[3] ?? "";
    const kind = /<failure\b/.test(body) ? "failure" : /<error\b/.test(body) ? "error" : null;
    out.push({ binaryId: attr("classname"), name: attr("name"), ok: kind === null, ...(kind === "error" ? { error: true } : {}) });
  }
  return out;
}

/** nextest's exit code for a run whose only problem is failed tests (its others: 4 no tests,
 * 96 setup error, 101 build failed, 104 test list creation failed, …). */
export const TEST_RUN_FAILED = 100;

/**
 * Why a failed nextest run must not be rerun, or null when every failure is a named test case
 * with a <failure> (a panic, an abort or a signal in that test's own process): another exit code,
 * no report, an <error> case (nextest could not run the test: a binary-level problem), an error
 * the report holds outside any test case, or a failed run whose report names no failed case.
 */
export function rerunRefusal(status, xml) {
  if (status === 0) return null;
  if (status !== TEST_RUN_FAILED) return `cargo nextest exited ${status}, not ${TEST_RUN_FAILED} (its code for failed tests): a build, listing or setup error`;
  if (xml === null) return "cargo nextest wrote no JUnit report";
  const cases = parseJunit(xml);
  const err = cases.find((c) => c.error);
  if (err) return `nextest could not run ${label(err)} (a JUnit <error>, not a test's failure): a binary-level problem`;
  if (/<error\b/.test(xml.replace(/<testcase\b[\s\S]*?(\/>|<\/testcase>)/g, ""))) return "the JUnit report holds an error outside any test case";
  if (!cases.some((c) => !c.ok)) return `cargo nextest exited ${status} but its report names no failed test`;
  return null;
}

const readJunit = (targetDir) => (existsSync(junitPath(targetDir)) ? parseJunit(readFileSync(junitPath(targetDir), "utf8")) : null);
const label = (f) => `${f.binaryId} ${f.name}`;

/** Runs the crates' tests; records the failed ones in `failedFile`; returns the exit status. */
export function nextestRun(crates, { targetDir, failedFile, root, spawn = spawnSync }) {
  rmSync(junitPath(targetDir), { force: true });
  writeToolConfig(targetDir);
  const reuse = haveReuse(targetDir);
  if (!reuse) console.log("land-rust-tests: no reuse-build metadata from the build step: nextest builds (a no-op) before it runs");
  const r = spawn("cargo", nextestArgs(selection(crates), { targetDir, reuse }), { cwd: root, stdio: "inherit" });
  const status = r.status ?? 1;
  const xml = existsSync(junitPath(targetDir)) ? readFileSync(junitPath(targetDir), "utf8") : null;
  const cases = xml === null ? null : parseJunit(xml);
  const failed = (cases ?? []).filter((c) => !c.ok).map(({ binaryId, name }) => ({ binaryId, name }));
  // A rerun can only absorb failures pinned on test cases; anything else fails for good (it is
  // recorded, and `rerun` refuses, saying why).
  const refuse = rerunRefusal(status, xml);
  writeFileSync(failedFile, `${JSON.stringify({ runner: "nextest", tests: failed, refuse }, null, 1)}\n`);
  for (const f of failed) console.log(`land-rust-tests: FAILED ${label(f)}`);
  recordFailed([...failed.map(label), ...(refuse ? [`(not a test) ${refuse}`] : [])]);
  if (refuse) console.log(`land-rust-tests: ${refuse}: no rerun can help`);
  console.log(`land-rust-tests: nextest over ${crates.length} crates: ${cases ? cases.length : "no"} tests reported, ${failed.length} failed, exit ${status}`);
  return status === 0 ? 0 : 1;
}

/** The rerun's verdict: failed tests that passed now (flaky) and those that did not. */
export function nextestVerdict(failed, cases, status) {
  const now = new Map((cases ?? []).map((c) => [label(c), c.ok]));
  const flaky = failed.filter((f) => now.get(label(f)) === true);
  const again = failed.filter((f) => now.get(label(f)) !== true);
  return { flaky, again, ok: status === 0 && again.length === 0 };
}

/** Reruns `failed` alone, serially; names the flaky ones; passes only on a clean exit with all passing. */
export function nextestRerun(failed, { targetDir, root, spawn = spawnSync, env = process.env }) {
  rmSync(junitPath(targetDir), { force: true });
  writeToolConfig(targetDir);
  console.log(`land-rust-tests: rerunning ${failed.length} failed test(s) through nextest, one at a time`);
  const r = spawn("cargo", nextestArgs(rerunFilter(failed), { serial: true, targetDir, reuse: haveReuse(targetDir) }), { cwd: root, stdio: "inherit" });
  const status = r.status ?? 1;
  const v = nextestVerdict(failed, readJunit(targetDir), status);
  for (const f of v.flaky) console.log(`\nFLAKY: ${label(f)}\n  failed beside the other tests, passed when rerun alone`);
  for (const f of v.again) console.log(`land-rust-tests: FAILED again ${label(f)}`);
  recordFailed(v.again.map(label), env);
  if (status !== 0 && v.again.length === 0) console.log(`land-rust-tests: the rerun exited ${status}: it does not pass`);
  if (env.LAND_FLAKY_FILE) appendFileSync(env.LAND_FLAKY_FILE, v.flaky.map((f) => `${label(f)}\n`).join(""));
  console.log(`land-rust-tests: rerun: ${v.flaky.length} passed (flaky), ${v.again.length} failed again, exit ${status}`);
  return v.ok ? 0 : 1;
}

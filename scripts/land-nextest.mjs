// The land check's Rust tests through cargo-nextest (scripts/land-rust-tests.mjs picks it when it
// is installed; LAND_RUST_RUNNER=cargo keeps the plain binary runner, CI's `cargo test` way).
//
// `run` is `cargo nextest run --release --no-fail-fast --profile land -E 'package(a) | …'`: the
// selection is a filterset, never `-p`, so cargo resolves features over every default member, its
// build is the one `land-rust-tests.mjs build` already made (a no-op), and nextest runs those
// binaries, each test in its own process, many at once, through .cargo/config.toml's runner. The
// `land` profile (.config/nextest.toml) is the default one plus a JUnit report, from which the
// failed tests are recorded as (binary id, test name). `rerun` runs exactly those, one at a time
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

/** `cargo nextest run` arguments for a filter; serial for the rerun. */
export const nextestArgs = (expr, { serial = false, targetDir } = {}) => [
  "nextest", "run", "--release", "--no-fail-fast", "--profile", PROFILE, ...(serial ? ["-j", "1"] : []),
  ...(targetDir ? ["--tool-config-file", `land-check:${toolConfigPath(targetDir)}`] : []), "-E", expr,
];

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
    out.push({ binaryId: attr("classname"), name: attr("name"), ok: !/<(failure|error)\b/.test(body) });
  }
  return out;
}

const readJunit = (targetDir) => (existsSync(junitPath(targetDir)) ? parseJunit(readFileSync(junitPath(targetDir), "utf8")) : null);
const label = (f) => `${f.binaryId} ${f.name}`;

/** Runs the crates' tests; records the failed ones in `failedFile`; returns the exit status. */
export function nextestRun(crates, { targetDir, failedFile, root, spawn = spawnSync }) {
  rmSync(junitPath(targetDir), { force: true });
  writeToolConfig(targetDir);
  const r = spawn("cargo", nextestArgs(selection(crates), { targetDir }), { cwd: root, stdio: "inherit" });
  const status = r.status ?? 1;
  const cases = readJunit(targetDir);
  const failed = (cases ?? []).filter((c) => !c.ok).map(({ binaryId, name }) => ({ binaryId, name }));
  writeFileSync(failedFile, `${JSON.stringify({ runner: "nextest", tests: failed }, null, 1)}\n`);
  for (const f of failed) console.log(`land-rust-tests: FAILED ${label(f)}`);
  recordFailed(failed.map(label));
  if (status !== 0 && failed.length === 0) console.log(`land-rust-tests: cargo nextest exited ${status} with no failed test in its report (a build error, a binary that would not list its tests): no rerun can help`);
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
  const r = spawn("cargo", nextestArgs(rerunFilter(failed), { serial: true, targetDir }), { cwd: root, stdio: "inherit" });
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

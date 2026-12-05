// The land check's Rust tests (scripts/land-plan.mjs): the default members built once as CI builds
// them, then only the selected crates' test binaries run.
//
//   node scripts/land-rust-tests.mjs build                 # cargo test --release --no-run (default members)
//   node scripts/land-rust-tests.mjs run <crate>… [--jobs N]
//   node scripts/land-rust-tests.mjs rerun                 # the binaries `run` saw fail, one at a time
//
// `build` is CI's `cargo test --release` without running anything: one feature resolution over the
// default members, so testing a few crates never rebuilds their dependencies with other features
// (a `-p` subset would) and the binaries are the ones CI tests. It records the test executables
// in `$CARGO_TARGET_DIR/land-tests.json`. `run` runs those of the named crates the way `cargo test`
// does: from the package's directory, through the target's runner from .cargo/config.toml, with
// cargo's run-time variables and library path, one after another (or N at a time, each one's
// output printed when it ends); every binary runs, and it fails at the end if any failed. Doc
// tests are not binaries: `cargo test --release --doc` runs them (land-plan.mjs's "doc tests").
// With cargo-nextest installed, `run` and `rerun` go through it instead (scripts/land-nextest.mjs:
// the same binaries, each test in its own process, many at once: 2-3x faster on crate suites);
// LAND_RUST_RUNNER=cargo keeps the binary runner above. A missing nextest falls back to it.
import { spawn, spawnSync } from "node:child_process";
import { accessSync, appendFileSync, constants, existsSync, readFileSync, rmSync, statfsSync, writeFileSync } from "node:fs";
import { dirname, join, posix, relative, win32 } from "node:path";
import { fileURLToPath } from "node:url";
import { hasNextest, nextestRerun, nextestRun, recordFailed, reusePaths, runnerChoice, writeReuseMetadata } from "./land-nextest.mjs";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
/** The binaries the last `run` saw fail (what `rerun` runs), in the target dir. */
export const FAILED_FILE = "land-tests-failed.json";

/** Test executables and native library dirs from `cargo --message-format=json` lines. */
export function parseArtifacts(lines, packages) {
  const tests = [];
  const linked = new Set();
  for (const line of lines) {
    if (!line.startsWith("{")) continue;
    let m;
    try {
      m = JSON.parse(line);
    } catch {
      continue;
    }
    if (m.reason === "build-script-executed") for (const p of m.linked_paths ?? []) linked.add(p.replace(/^[a-z-]+=/, ""));
    if (m.reason !== "compiler-artifact" || !m.executable || !m.profile?.test) continue;
    const pkg = packages.get(m.manifest_path);
    tests.push({ crate: pkg?.name, version: pkg?.version, manifest: m.manifest_path, target: m.target.name, kind: m.target.kind, src: m.target.src_path, exe: m.executable });
  }
  return { tests, linked: [...linked] };
}

/** The examples the TypeScript tests run as built binaries (apps/finisherd/test/support/fresh-bins.ts): `cargo test --release --no-run` builds them beside the test binaries. */
export const REQUIRED_EXAMPLES = ["make_fixture"];

/** The executables of the examples named in `names` that `cargo --message-format=json` lines report built. */
export function builtExamples(lines, names = REQUIRED_EXAMPLES) {
  const built = new Map();
  for (const line of lines) {
    if (!line.startsWith("{")) continue;
    let m;
    try {
      m = JSON.parse(line);
    } catch {
      continue;
    }
    if (m.reason === "compiler-artifact" && m.executable && m.target?.kind?.includes("example") && names.includes(m.target.name)) built.set(m.target.name, m.executable);
  }
  return built;
}

/** scripts/tmpfs-test-runner.sh's floor: with less free in /dev/shm, the tests' temp dirs stay on the disk. */
export const TMPFS_FLOOR_MIB = 512;
const TMPFS_MAGIC = 0x01021994;

/**
 * A warning when this check's Rust tests will keep their temp dirs on the disk although the
 * tmpfs runner would have moved them (Linux, no TMPDIR or FIN_TEST_TMPDIR chosen, and /dev/shm
 * a tmpfs that is not writable or is short of the runner's floor), else null. It is read once, at
 * the start: the runner checks again for each binary, so a /dev/shm that fills mid-run goes unreported. On a disk the store tests' fsyncs can make
 * the step several times slower, so the log says why (a full /dev/shm once stalled a host).
 */
export function tmpfsWarning({
  env = process.env,
  platform = process.platform,
  statfs = statfsSync,
  writable = (p) => accessSync(p, constants.W_OK),
} = {}) {
  if (platform !== "linux" || env.FIN_TEST_TMPDIR || env.TMPDIR) return null;
  let st;
  try {
    st = statfs("/dev/shm");
  } catch {
    return null;
  }
  if (st.type !== TMPFS_MAGIC) return null;
  const slower = "the tests' temp dirs go to the disk, where their fsyncs can make this step several times slower";
  try {
    writable("/dev/shm");
  } catch {
    return `land-rust-tests: WARNING: /dev/shm is not writable: ${slower}`;
  }
  const free = Math.floor((Number(st.bavail) * Number(st.bsize)) / 1048576);
  if (free >= TMPFS_FLOOR_MIB) return null;
  return `land-rust-tests: WARNING: /dev/shm has ${free} MiB free, under scripts/tmpfs-test-runner.sh's ${TMPFS_FLOOR_MIB} MiB: ${slower} (stale .tmp* dirs in /dev/shm are the usual cause)`;
}

/** The runner .cargo/config.toml gives this OS (`[target.'cfg(target_os = "…")'] runner = "…"`), or null. */
export function runnerOf(configText, platform = process.platform) {
  const os = { linux: "linux", darwin: "macos", win32: "windows" }[platform];
  let inSection = false;
  for (const line of configText.split("\n")) {
    const h = /^\s*\[(.+)\]\s*$/.exec(line);
    if (h) inSection = h[1].replace(/\s+/g, "") === `target.'cfg(target_os="${os}")'`;
    const r = inSection && /^\s*runner\s*=\s*"([^"]+)"/.exec(line);
    if (r) return r[1];
  }
  return null;
}

/** The environment `cargo test` gives a test binary. Not reproduced, as no test reads them at run
 * time: a triple-specific runner (`target.<triple>.runner`), CARGO_PKG_AUTHORS and the other
 * metadata fields, and paths through a symlinked target dir. */
export function testEnv(t, { env = process.env, targetDir, linked = [], sysrootLib, platform = process.platform }) {
  const libVar = platform === "win32" ? "PATH" : platform === "darwin" ? "DYLD_FALLBACK_LIBRARY_PATH" : "LD_LIBRARY_PATH";
  // Paths spelled for `platform`, not the host (#228: a Windows host joined a Linux one's with `\`).
  const path = platform === "win32" ? win32 : posix;
  const dirs = [...linked.filter((d) => d.startsWith(targetDir)), path.join(targetDir, "release", "deps"), path.join(targetDir, "release"), ...(sysrootLib ? [sysrootLib] : [])];
  const prev = env[libVar];
  return {
    ...env,
    CARGO: env.CARGO ?? "cargo",
    CARGO_MANIFEST_DIR: path.dirname(t.manifest),
    CARGO_MANIFEST_PATH: t.manifest,
    CARGO_PKG_NAME: t.crate ?? "",
    CARGO_PKG_VERSION: t.version ?? "",
    CARGO_CRATE_NAME: t.target.replaceAll("-", "_"),
    CARGO_PRIMARY_PACKAGE: "1",
    [libVar]: [...dirs, ...(prev ? [prev] : [])].join(platform === "win32" ? ";" : ":"),
  };
}

const targetDir = () => {
  if (process.env.CARGO_TARGET_DIR) return process.env.CARGO_TARGET_DIR;
  const m = spawnSync("cargo", ["metadata", "-q", "--format-version", "1", "--no-deps"], { cwd: ROOT, encoding: "utf8", maxBuffer: 1 << 30 });
  return JSON.parse(m.stdout).target_directory;
};

function build() {
  const meta = JSON.parse(spawnSync("cargo", ["metadata", "-q", "--format-version", "1", "--no-deps"], { cwd: ROOT, encoding: "utf8", maxBuffer: 1 << 30 }).stdout);
  const packages = new Map(meta.packages.map((p) => [p.manifest_path, p]));
  // A failed build must not leave the previous landing's list for `run` to execute.
  rmSync(join(meta.target_directory, "land-tests.json"), { force: true });
  for (const f of Object.values(reusePaths(meta.target_directory))) rmSync(f, { force: true });
  const r = spawnSync("cargo", ["test", "--release", "--no-run", "--message-format=json-render-diagnostics"], {
    cwd: ROOT, encoding: "utf8", maxBuffer: 1 << 30, stdio: ["ignore", "pipe", "inherit"],
  });
  if (r.status !== 0) {
    console.error(`land-rust-tests: cargo test --release --no-run failed (exit ${r.status})`);
    return 1;
  }
  const lines = r.stdout.split("\n");
  // vitest runs under CI=true here (its setup builds nothing): a test that runs one of these must find it built, never run cargo itself (#1034).
  const missing = REQUIRED_EXAMPLES.filter((n) => !builtExamples(lines).has(n));
  if (missing.length > 0) {
    console.error(`land-rust-tests: cargo test --release --no-run did not build the example(s) ${missing.join(", ")}, which the TypeScript tests run from the target dir`);
    return 1;
  }
  const out = parseArtifacts(lines, packages);
  writeFileSync(join(meta.target_directory, "land-tests.json"), `${JSON.stringify(out, null, 1)}\n`);
  console.log(`land-rust-tests: ${out.tests.length} test binaries of ${new Set(out.tests.map((t) => t.crate)).size} crates built`);
  // nextest's reuse-build metadata, so the test group runs these binaries without a cargo build.
  if (runnerChoice(process.env, () => hasNextest()).runner === "nextest" && !writeReuseMetadata(meta.target_directory, { root: ROOT })) {
    console.log("land-rust-tests: nextest's reuse-build metadata could not be written: `run` lets nextest build (a no-op) instead");
  }
  return 0;
}

function runOne(t, ctx, capture) {
  return new Promise((done) => {
    const runner = ctx.runner ? [join(ROOT, ctx.runner)] : [];
    const [cmd, ...args] = [...runner, t.exe];
    const header = `     Running ${relative(ROOT, t.src)} (${relative(ctx.targetDir, t.exe)})\n`;
    if (!capture) process.stdout.write(header);
    const child = spawn(cmd, args, { cwd: dirname(t.manifest), env: testEnv(t, ctx), stdio: ["ignore", capture ? "pipe" : "inherit", capture ? "pipe" : "inherit"] });
    let text = header;
    if (capture) {
      child.stdout.on("data", (d) => (text += d));
      child.stderr.on("data", (d) => (text += d));
    }
    child.on("close", (code, signal) => {
      if (capture) process.stdout.write(text);
      done({ t, ok: code === 0, why: signal ? `signal ${signal}` : `exit ${code}` });
    });
    child.on("error", (e) => done({ t, ok: false, why: e.message }));
  });
}

/** A test binary's name in reports: its crate and source. */
export const label = (t) => `${t.crate} ${relative(ROOT, t.src)}`;

function context(dir, linked) {
  const config = join(ROOT, ".cargo", "config.toml");
  const sysroot = spawnSync("rustc", ["--print", "target-libdir"], { cwd: ROOT, encoding: "utf8" }).stdout?.trim();
  return { targetDir: dir, linked, sysrootLib: sysroot || undefined, runner: existsSync(config) ? runnerOf(readFileSync(config, "utf8")) : null };
}

async function runAll(picked, ctx, jobs) {
  const results = [];
  let next = 0;
  const worker = async () => {
    while (next < picked.length) results.push(await runOne(picked[next++], ctx, jobs > 1));
  };
  await Promise.all(Array.from({ length: Math.max(1, jobs) }, worker));
  return results;
}

async function run(crates, jobs) {
  const dir = targetDir();
  const file = join(dir, "land-tests.json");
  const failedFile = join(dir, FAILED_FILE);
  rmSync(failedFile, { force: true });
  if (!existsSync(file)) {
    console.error(`land-rust-tests: ${file} is missing: run \`node scripts/land-rust-tests.mjs build\` first`);
    return 1;
  }
  const { tests, linked } = JSON.parse(readFileSync(file, "utf8"));
  const want = new Set(crates);
  const picked = tests.filter((t) => want.has(t.crate));
  const missing = crates.filter((c) => !tests.some((t) => t.crate === c));
  if (missing.length) console.log(`land-rust-tests: no test binaries for ${missing.join(", ")} (none built in the default members)`);
  const choice = runnerChoice(process.env, () => hasNextest());
  if (choice.note) console.log(choice.note);
  if (choice.runner === "none") return 2;
  const tmpfs = tmpfsWarning();
  if (tmpfs) console.log(tmpfs);
  if (choice.runner === "nextest") {
    const has = crates.filter((c) => !missing.includes(c));
    if (has.length === 0) {
      writeFileSync(failedFile, `${JSON.stringify({ runner: "nextest", tests: [] })}\n`);
      return 0;
    }
    return nextestRun(has, { targetDir: dir, failedFile, root: ROOT });
  }
  const results = await runAll(picked, context(dir, linked), jobs);
  const failed = results.filter((r) => !r.ok);
  // What `rerun` runs again: the failed binaries, with the library dirs to run them.
  writeFileSync(failedFile, `${JSON.stringify({ tests: failed.map((f) => f.t), linked }, null, 1)}\n`);
  for (const f of failed) console.log(`land-rust-tests: FAILED ${label(f.t)} (${f.why})`);
  recordFailed(failed.map((f) => label(f.t)));
  console.log(`land-rust-tests: ${picked.length} binaries of ${crates.length} crates, ${failed.length} failed`);
  return failed.length ? 1 : 0;
}

/** Splits a rerun's results: the binaries that passed this time (flaky) and those that failed again. */
export function rerunVerdict(results) {
  return { flaky: results.filter((r) => r.ok).map((r) => label(r.t)), again: results.filter((r) => !r.ok).map((r) => `${label(r.t)} (${r.why})`) };
}

/** Runs the binaries the last `run` saw fail, one at a time. Passes only when every one passes;
 * names each one that passed (flaky) in $LAND_FLAKY_FILE and in a FLAKY block of the log. */
async function rerun() {
  const dir = targetDir();
  const failedFile = join(dir, FAILED_FILE);
  if (!existsSync(failedFile)) {
    console.log(`land-rust-tests: no ${FAILED_FILE} (the run ended before its binaries did): nothing to rerun`);
    return 1;
  }
  const { runner, tests, linked, refuse } = JSON.parse(readFileSync(failedFile, "utf8"));
  if (refuse) {
    console.log(`land-rust-tests: no rerun: ${refuse}`);
    return 1;
  }
  if (tests.length === 0) {
    console.log("land-rust-tests: the run failed but no binary or test did: nothing to rerun");
    return 1;
  }
  if (runner === "nextest") return nextestRerun(tests, { targetDir: dir, root: ROOT });
  console.log(`land-rust-tests: rerunning ${tests.length} failed binar${tests.length === 1 ? "y" : "ies"}, one at a time`);
  const { flaky, again } = rerunVerdict(await runAll(tests, context(dir, linked), 1));
  for (const f of flaky) console.log(`\nFLAKY: ${f}\n  failed beside the other tests, passed when rerun alone`);
  for (const f of again) console.log(`land-rust-tests: FAILED again ${f}`);
  recordFailed(again);
  if (process.env.LAND_FLAKY_FILE) appendFileSync(process.env.LAND_FLAKY_FILE, flaky.map((f) => `${f}\n`).join(""));
  console.log(`land-rust-tests: rerun: ${flaky.length} passed (flaky), ${again.length} failed again`);
  return again.length ? 1 : 0;
}

async function main(argv = process.argv.slice(2)) {
  const [cmd, ...rest] = argv;
  if (cmd === "build") return build();
  if (cmd === "rerun") return rerun();
  if (cmd === "run") {
    const j = rest.indexOf("--jobs");
    const jobs = Number(j === -1 ? process.env.LAND_RUST_JOBS ?? 1 : rest[j + 1]);
    const crates = rest.filter((a, i) => a !== "--jobs" && rest[i - 1] !== "--jobs");
    return run(crates, Number.isInteger(jobs) && jobs > 0 ? jobs : 1);
  }
  console.error("usage: land-rust-tests.mjs build | run <crate>… [--jobs N] | rerun");
  return 2;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) main().then((c) => (process.exitCode = c));

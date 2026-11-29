// `build:test`: the test addon (feature `test-hooks`) into `test/native/`, then its worker and
// launcher binaries (`copy-workers.mjs --test`). Local builds are incremental (#852): after a
// fin-core edit the addon's cargo calls drop from about 2 min to under 30 s, for about 5.5 GB of
// release incremental data in the target dir. `CARGO_BUILD_INCREMENTAL` turns it on over a cargo
// config's `[build] incremental = false`, which beats every profile. Not `CARGO_INCREMENTAL`: build
// scripts inherit that one, and sccache then fails every C compile it wraps ("incremental
// compilation is prohibited"). An exported `RUSTC_WRAPPER` is kept: sccache passes incremental Rust
// compiles through uncached, while clearing it changes the build inputs cargo and the C crates'
// build scripts track, so every C crate shared with a plain release build (`build`, land-check)
// would rebuild each time the two alternate (#852). CI starts from a cold target dir each run,
// where incremental data only costs, so it keeps the default.
//
// The addon step runs the cargo build `napi build` runs (same args and env, so cargo's
// fingerprints match and either path reuses the other's build) and copies the library only when
// its size or mtime changed (addon-copy.mjs): napi's own copy hashes the unchanged 66 MB addon for
// 6.5-15 s each run. A host napi names differently, or a CARGO_BUILD_TARGET, keeps `napi build`.
import { spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { addonNames, cargoBuild, hostTriple, needsCopy, stampOf, sweepTemps, tempPath } from "./addon-copy.mjs";

const pkg = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const env = process.env.CI ? process.env : { ...process.env, CARGO_BUILD_INCREMENTAL: "true" };
const require = createRequire(join(pkg, "package.json"));
const napi = join(dirname(require.resolve("@napi-rs/cli/package.json")), "dist", "cli.js");
const manifest = "../../crates/fin-node/Cargo.toml";
const outDir = join(pkg, "test", "native");
const stampPath = join(outDir, ".fin-node.stamp");

function run(cmd, args, runEnv = env, capture = false) {
  const r = spawnSync(cmd, args, { cwd: pkg, env: runEnv, stdio: capture ? ["ignore", "pipe", "inherit"] : "inherit", encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });
  if (r.error || r.status !== 0) {
    console.error(`build-test: ${cmd} ${args.join(" ")} failed${r.error ? `: ${r.error.message}` : ""}`);
    process.exit(r.status ?? 1);
  }
  return r.stdout;
}

function napiBuild() {
  run(process.execPath, [napi, "build", "--platform", "--release", "--manifest-path", manifest, "--output-dir", "test/native", "--no-js", "--features", "test-hooks"]);
}

function readStamp() {
  try {
    return JSON.parse(readFileSync(stampPath, "utf8"));
  } catch {
    return null;
  }
}

function statOrNull(path) {
  try {
    return statSync(path);
  } catch {
    return null;
  }
}

// Copy then rename, each through a name unique to this process: a running test never sees a
// half-written addon, and two builds at once never write the same temp file.
function replace(src, dest) {
  const tmp = tempPath(dest);
  try {
    copyFileSync(src, tmp);
    renameSync(tmp, dest);
  } finally {
    rmSync(tmp, { force: true });
  }
}

function addon() {
  const rustc = env.CARGO_BUILD_TARGET ? null : spawnSync("rustc", ["-vV"], { cwd: pkg, env, encoding: "utf8" });
  const triple = rustc && rustc.status === 0 ? hostTriple(rustc.stdout) : null;
  const names = triple && addonNames(triple, require("./package.json").napi.binaryName);
  if (!names) return napiBuild();
  const { command, args, envs } = cargoBuild(triple, manifest, "test-hooks", env);
  run(command, args, { ...env, ...envs });
  const target = JSON.parse(run("cargo", ["metadata", "--format-version", "1", "--no-deps", "--manifest-path", manifest], env, true)).target_directory;
  const src = join(target, triple, "release", names.lib);
  const dest = join(outDir, names.out);
  mkdirSync(outDir, { recursive: true });
  sweepTemps(outDir, ["fin-node"]);
  const srcStat = statSync(src);
  if (!needsCopy(readStamp(), src, srcStat, statOrNull(dest))) return;
  replace(src, dest);
  const stampTmp = tempPath(stampPath);
  writeFileSync(stampTmp, `${JSON.stringify(stampOf(src, srcStat, statSync(dest)))}\n`);
  renameSync(stampTmp, stampPath);
}

addon();
run(process.execPath, [join(pkg, "scripts", "copy-workers.mjs"), "--test"]);

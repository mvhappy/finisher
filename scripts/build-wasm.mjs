// The two wasm builds of `fin-wasm` (6F Decision 2) and their checks:
//   main    cargo build --profile wasm-release --target wasm32-unknown-unknown -p fin-wasm
//           → wasm-bindgen --target web → packages/preview/dist/wasm/{fin_wasm.js, fin_wasm_bg.wasm}
//   worklet cargo build --profile wasm-release … --no-default-features --features worklet
//           → copied as is → packages/preview/dist/wasm/fin_wasm_worklet.wasm (imports nothing)
// Both use `[profile.wasm-release]` (Cargo.toml: release + codegen-units 1 + stripped symbols), so
// they read target/wasm32-unknown-unknown/wasm-release/, not release/.
// then the size budget (main ≤ 14 MiB, worklet ≤ 2 MiB, uncompressed; raised only by a plan note:
// 12 → 14 MiB by 6F Task 17's, for Lottie's plan in the main build; the next breach is met by a
// size pass, wasm-opt or a wasm-only size profile with the owner's approval, before any raise).
//
// `--parity` builds a third, test-only module instead (6F Task 21): `--features parity` (the main
// build plus the CPU reference and the parity bindings) → wasm-bindgen → `fin_wasm_parity{.js,
// _bg.wasm}` under this checkout's preview target (`parityDir`), never under `dist/`, so it never
// reaches sub-project 9; the harness serves it to the T1 and T0 parity specs alone.
//
// The wasm-bindgen CLI is a build tool pinned to exactly the locked `wasm-bindgen` crate (the CLI
// refuses a schema mismatch; third_party/preview-tools.json records its age and licence). It is
// found through `WASM_BINDGEN` or `<tools root>/bin/wasm-bindgen` (`FIN_TOOLS_ROOT`, else
// `tools/wasm-bindgen-<locked version>/` under the cache root of scripts/cache-root.mjs, never
// inside the checkout, one per version so checkouts sharing the cache never replace each
// other's) and is
// never installed behind your back: a missing or mismatching CLI fails with the install command.
import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readFileSync, realpathSync, statSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { wasmBindgenRoot } from "./cache-root.mjs";
import { checkoutTarget } from "./fetch-electron-ffmpeg.mjs";

const MiB = 1024 * 1024;
export const BUDGETS = { main: 14 * MiB, worklet: 2 * MiB };
export const MAIN_WASM = "fin_wasm_bg.wasm";
export const WORKLET_WASM = "fin_wasm_worklet.wasm";

export const repoRoot = () => resolve(dirname(fileURLToPath(import.meta.url)), "..");
/** Where the browser build lands (`FIN_WASM_DIR` overrides it, as for the Node loaders). */
export const outDir = (root = repoRoot(), env = process.env) => env.FIN_WASM_DIR ?? join(root, "packages/preview/dist/wasm");

/** The version of `crate` in `Cargo.lock`. */
export function lockedVersion(root, crate) {
  const lock = readFileSync(join(root, "Cargo.lock"), "utf8");
  const versions = [];
  for (const block of lock.split("[[package]]")) {
    if (new RegExp(`^\\s*name = "${crate}"\\s*$`, "m").test(block)) versions.push(/^\s*version = "([^"]+)"/m.exec(block)?.[1]);
  }
  if (versions.length === 0) throw new Error(`Cargo.lock has no package ${crate}`);
  // Two locked versions would make the CLI choice ambiguous: refuse rather than pick one.
  if (versions.length > 1) throw new Error(`Cargo.lock has ${versions.length} versions of ${crate} (${versions.join(", ")}); the wasm-bindgen CLI must match exactly one`);
  return versions[0];
}

/** The import section of a wasm module (`WebAssembly.Module.imports`). */
export const moduleImports = (bytes) => WebAssembly.Module.imports(new WebAssembly.Module(bytes));

export function installCommand(version, toolsRoot) {
  return `cargo install wasm-bindgen-cli --version =${version} --locked --root ${toolsRoot}`;
}

/** Sizes against the budget: one message per file that is missing or over. */
export function checkBudget(dir, budgets = BUDGETS) {
  const problems = [];
  for (const [file, limit] of [[MAIN_WASM, budgets.main], [WORKLET_WASM, budgets.worklet]]) {
    const path = join(dir, file);
    if (!existsSync(path)) problems.push(`${path} is missing`);
    else if (statSync(path).size > limit) problems.push(`${file} is ${statSync(path).size} bytes, over its budget of ${limit} (raising it needs a plan note)`);
  }
  return problems;
}

/** The parity build's glue and module names (`--out-name fin_wasm_parity`). */
export const PARITY_GLUE = "fin_wasm_parity.js";
export const PARITY_WASM = "fin_wasm_parity_bg.wasm";

/**
 * Where the parity build lands: `FIN_PARITY_WASM_DIR`, else `parity-wasm/` under this checkout's
 * preview target (outside the checkout). Never inside `dist/`: refused if it would be.
 */
export function parityDir(root = repoRoot(), env = process.env) {
  const dir = resolve(env.FIN_PARITY_WASM_DIR ?? join(checkoutTarget(root, env), "parity-wasm"));
  const dist = resolve(root, "packages/preview/dist");
  if (dir === dist || dir.startsWith(dist + "/") || dir.startsWith(dist + "\\")) throw new Error(`the parity build must not go into ${dist} (it is test-only): ${dir}`);
  return dir;
}

export function locateWasmBindgen({ root = repoRoot(), env = process.env, lockedVersion: locked } = {}) {
  const exe = process.platform === "win32" ? "wasm-bindgen.exe" : "wasm-bindgen";
  if (env.WASM_BINDGEN) {
    if (!existsSync(env.WASM_BINDGEN)) throw new Error(`WASM_BINDGEN=${env.WASM_BINDGEN} does not exist`);
    return { path: env.WASM_BINDGEN, source: "WASM_BINDGEN" };
  }
  const want = () => locked ?? lockedVersion(root, "wasm-bindgen");
  const toolsRoot = env.FIN_TOOLS_ROOT ?? wasmBindgenRoot({ root, env, version: want() });
  const path = join(toolsRoot, "bin", exe);
  if (existsSync(path)) return { path, source: toolsRoot };
  throw new Error(`wasm-bindgen ${want()} not found at ${path}. Fix: ${installCommand(want(), toolsRoot)}  (or point WASM_BINDGEN at it)`);
}

/** Runs `wasm-bindgen --version`; returns the version when it equals `want`, else throws. */
export function verifyWasmBindgen(path, want) {
  const r = spawnSync(path, ["--version"], { encoding: "utf8" });
  const got = /wasm-bindgen\s+(\S+)/.exec(r.stdout ?? "")?.[1];
  if (got !== want) throw new Error(`${path} is wasm-bindgen ${got ?? "(unreadable)"}, Cargo.lock has ${want}: they must be equal. Fix: ${installCommand(want, dirname(dirname(path)))}`);
  return got;
}

function run(cmd, args, env, what) {
  const r = spawnSync(cmd, args, { stdio: "inherit", env, cwd: repoRoot() });
  if (r.status !== 0) throw new Error(`${what} failed (${cmd} ${args.join(" ")}${r.error ? `: ${r.error.message}` : ""})`);
}

function targetDirectory(root, env) {
  if (env.CARGO_TARGET_DIR) return resolve(root, env.CARGO_TARGET_DIR);
  const r = spawnSync("cargo", ["metadata", "--format-version", "1", "--no-deps"], { encoding: "utf8", cwd: root, maxBuffer: 64 * MiB });
  return JSON.parse(r.stdout).target_directory;
}

/** The cargo profile of both builds (Cargo.toml's `[profile.wasm-release]`). */
export const WASM_PROFILE = "wasm-release";

/** The cargo arguments of one build of `fin-wasm`. */
export function cargoArgs(features) {
  return ["build", "--profile", WASM_PROFILE, "--locked", "--target", "wasm32-unknown-unknown", "-p", "fin-wasm", ...features];
}

/** Where cargo leaves `fin_wasm.wasm` under a target directory (the profile's directory, not `release/`). */
export function builtWasm(target) {
  return join(target, "wasm32-unknown-unknown", WASM_PROFILE, "fin_wasm.wasm");
}

export function build({ root = repoRoot(), env = process.env } = {}) {
  const want = lockedVersion(root, "wasm-bindgen");
  const tool = locateWasmBindgen({ root, env, lockedVersion: want });
  verifyWasmBindgen(tool.path, want);
  const out = outDir(root, env);
  const built = builtWasm(targetDirectory(root, env));
  const cargo = (features) => run("cargo", cargoArgs(features), env, "cargo build");
  mkdirSync(out, { recursive: true });
  // Both builds write fin_wasm.wasm: the worklet is copied out before the main build replaces it.
  cargo(["--no-default-features", "--features", "worklet"]);
  copyFileSync(built, join(out, WORKLET_WASM));
  cargo([]);
  run(tool.path, ["--target", "web", "--out-dir", out, "--out-name", "fin_wasm", built], env, "wasm-bindgen");
  const problems = checkBudget(out);
  const imports = moduleImports(readFileSync(join(out, WORKLET_WASM)));
  if (imports.length) problems.push(`the worklet module imports ${JSON.stringify(imports)}: its import section must be empty`);
  if (problems.length) throw new Error(problems.join("\n"));
  return { out, main: statSync(join(out, MAIN_WASM)).size, worklet: statSync(join(out, WORKLET_WASM)).size };
}

/** The parity build (`--features parity`), for the harness only: `{out, size}`. */
export function buildParity({ root = repoRoot(), env = process.env } = {}) {
  const want = lockedVersion(root, "wasm-bindgen");
  const tool = locateWasmBindgen({ root, env, lockedVersion: want });
  verifyWasmBindgen(tool.path, want);
  const out = parityDir(root, env);
  mkdirSync(out, { recursive: true });
  run("cargo", cargoArgs(["--features", "parity"]), env, "cargo build (parity)");
  run(tool.path, ["--target", "web", "--out-dir", out, "--out-name", "fin_wasm_parity", builtWasm(targetDirectory(root, env))], env, "wasm-bindgen (parity)");
  return { out, size: statSync(join(out, PARITY_WASM)).size };
}

// Node runs the main module by its real path, so a script reached through a link (macOS `/tmp`,
// `/var` → `/private/…`) compares its real path, or it would exit 0 having done nothing.
if (process.argv[1] !== undefined && existsSync(process.argv[1]) && import.meta.url === pathToFileURL(realpathSync(process.argv[1])).href) {
  try {
    if (process.argv.includes("--parity")) {
      const { out, size } = buildParity();
      console.log(`build-wasm: ${out}: parity ${size} B (test-only, never in dist/)`);
    } else {
      const { out, main, worklet } = build();
      console.log(`build-wasm: ${out}: main ${main} B (budget ${BUDGETS.main}), worklet ${worklet} B (budget ${BUDGETS.worklet})`);
    }
  } catch (e) {
    console.error(`build-wasm: ${e.message}`);
    process.exitCode = 1;
  }
}

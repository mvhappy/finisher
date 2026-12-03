// A server one synthetic model step newer (arch D49, D39, #317): fin-node, fin-workers and
// fin-sandbox-exec built with fin-core's test-only feature `test-skew-<class>` (SCHEMA_VERSION
// one past the tree's, the op `skew.probe`, the step additive or breaking), for the skew rows.
// The same run builds the WASM client one step ahead with that feature (#720: fin-wasm's main
// build, bound for the web as build-wasm.mjs binds it), which the harness serves in `n+1/` against
// this tree's server.
//
//   node scripts/build-skew-next.mjs --class additive|breaking [--clean]
//
// Everything goes under `<CARGO_TARGET_DIR>/skew-next/<class>/`, never a default profile dir,
// never inside the checkout, never `packages/fin-node/` or its `test/native/` (the shipped and
// the vitest addons stay as they are):
//   target/  the build's own CARGO_TARGET_DIR (a feature build never shares the default dirs);
//   addon/   the `.node` file with `fin-workers` and `fin-sandbox-exec` beside it, as
//            packages/fin-node/scripts/copy-workers.mjs lays them out;
//   client/wasm/  `fin_wasm.js` and `fin_wasm_bg.wasm` of the client one step ahead.
// The wasm-bindgen CLI is build-wasm.mjs's (located and version-checked before any step; a
// missing one builds nothing). The last line printed is the addon directory: the harness starts finisherd with
// FIN_NODE_BINARY_DIR set to it (packages/fin-node/native.js). One class per run: the two
// features exclude each other (fin-core refuses both). A failed build removes the class's
// directory. `--clean` removes `<CARGO_TARGET_DIR>/skew-next/`. check-skew-features.mjs keeps
// the features out of every other manifest, script and workflow.
// Exit status: 0 built; 1 refused or failed; 128 + n killed by signal n in a build step; 75 the
// machine is not fit (SKEW_NEXT_DISK: under the free-disk floor), which land-check.sh reads as
// "not this branch": the same code as its own disk and tool checks.
import { spawnSync } from "node:child_process";
import { pnpmSync } from "./run-pnpm.mjs";
import { constants as osConstants } from "node:os";
import { chmodSync, copyFileSync, existsSync, mkdirSync, realpathSync, renameSync, rmSync, statfsSync } from "node:fs";
import { basename, dirname, isAbsolute, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { locateWasmBindgen, lockedVersion, verifyWasmBindgen } from "./build-wasm.mjs";
import { sourcesNow, writeSourcesStamp } from "../packages/fin-node/scripts/sources-stamp.mjs";
import { rootArg } from "./walk.mjs";

export const CLASSES = ["additive", "breaking"];
const PROFILE_DIRS = new Set(["debug", "release", "wasm-release", "doc", "tmp", "build", "deps"]);
const MIN_FREE_GB = 25;
const BINARIES = ["fin-workers", "fin-sandbox-exec"];

class Refusal extends Error {}

/** The exit status for "the machine is not fit for this build" (EX_TEMPFAIL): land-check.sh reads it
 * as not this branch's fault and requeues the batch. Only a host's resources earn it (its disk), never a build failure. */
export const MACHINE_FAULT_EXIT = 75;

/** A refusal that is the host's fault (too little disk), not the caller's: exits MACHINE_FAULT_EXIT. */
export class MachineFault extends Refusal {}

/** A build step killed by a signal: the CLI exits 128 + the signal's number. */
export class Interrupted extends Error {
  constructor(signal) {
    super(`SKEW_NEXT_INTERRUPTED: a build step was killed by ${signal}`);
    this.signal = signal;
  }
}

const real = (p) => {
  let dir = resolve(p);
  const rest = [];
  while (!existsSync(dir)) {
    rest.unshift(basename(dir));
    dir = dirname(dir);
  }
  return join(realpathSync.native(dir), ...rest);
};
const inside = (child, parent) => {
  const rel = relative(parent, child);
  return rel === "" || (!rel.startsWith("..") && !isAbsolute(rel));
};

/** The one class `--class` names; refuses none, an unknown one and more than one. */
export function parseClass(argv) {
  const given = [];
  argv.forEach((a, i) => {
    if (a === "--class") given.push(argv[i + 1] ?? "");
    else if (a.startsWith("--class=")) given.push(a.slice(8));
  });
  const names = given.flatMap((g) => g.split(","));
  if (names.length !== 1 || !CLASSES.includes(names[0]))
    throw new Refusal(`SKEW_NEXT_CLASS: give exactly one --class, ${CLASSES.join(" or ")} (got ${given.length ? given.map((g) => JSON.stringify(g)).join(", ") : "none"}); the two features exclude each other`);
  return names[0];
}

/** `<CARGO_TARGET_DIR>/skew-next`; refuses an unset target, a profile dir and one inside the
 * checkout. */
export function skewNextDir(root, env = process.env) {
  if (!env.CARGO_TARGET_DIR)
    throw new Refusal("SKEW_NEXT_TARGET: CARGO_TARGET_DIR is unset; the skew-next build goes under <CARGO_TARGET_DIR>/skew-next/, outside the checkout");
  const target = real(env.CARGO_TARGET_DIR);
  if (PROFILE_DIRS.has(basename(target)))
    throw new Refusal(`SKEW_NEXT_TARGET: CARGO_TARGET_DIR=${target} is a profile dir; point it at the target dir itself`);
  if (inside(target, real(root)))
    throw new Refusal(`SKEW_NEXT_TARGET: CARGO_TARGET_DIR=${target} is inside the checkout; use one outside it`);
  return join(target, "skew-next");
}

/** The build of `cls` under `out`: each step's cwd, arguments and CARGO_TARGET_DIR; `bindgen` is
 * the wasm-bindgen CLI's path. */
export function steps(root, cls, out, bindgen) {
  const feature = `test-skew-${cls}`;
  const target = join(out, "target");
  const napi = ["exec", "napi", "build", "--platform", "--release", "--manifest-path", join(root, "crates/fin-node/Cargo.toml"), "--output-dir", join(out, "addon"), "--no-js", "--features", feature];
  const workers = ["build", "--release", "-p", "fin-workers", "--features", `fin-core/${feature}`];
  const sandbox = ["build", "--release", "-p", "fin-sandbox", "--bin", "fin-sandbox-exec", "--features", `fin-core/${feature}`];
  const wasm = ["build", "--release", "--locked", "--target", "wasm32-unknown-unknown", "-p", "fin-wasm", "--features", `fin-core/${feature}`];
  const bound = ["--target", "web", "--out-dir", join(out, "client", "wasm"), "--out-name", "fin_wasm", join(target, "wasm32-unknown-unknown", "release", "fin_wasm.wasm")];
  return [
    { cwd: join(root, "packages/fin-node"), cmd: "pnpm", args: napi, target },
    { cwd: root, cmd: "cargo", args: workers, target },
    { cwd: root, cmd: "cargo", args: sandbox, target },
    { cwd: root, cmd: "cargo", args: wasm, target },
    { cwd: root, cmd: bindgen, args: bound, target },
  ];
}

/** build-wasm.mjs's wasm-bindgen CLI, at exactly the locked version; throws with the install command. */
function findBindgen(root, env) {
  const want = lockedVersion(root, "wasm-bindgen");
  const tool = locateWasmBindgen({ root, env, lockedVersion: want });
  verifyWasmBindgen(tool.path, want);
  return tool.path;
}

/** Runs one build step: `pnpm` through `pnpmSync` (Windows quoting, #738); `cargo` and
 * wasm-bindgen directly, with no shell. */
function spawnStep(cwd, env, cmd, args) {
  const options = { cwd, env, stdio: ["ignore", "inherit", "inherit"] };
  const r = cmd === "pnpm" ? pnpmSync(args, options) : spawnSync(cmd, args, options);
  if (r.signal) throw new Interrupted(r.signal);
  if (r.status !== 0) throw new Error(`SKEW_NEXT_FAILED: ${cmd} ${args.join(" ")} failed${r.error ? ` (${r.error.message})` : ` (exit ${r.status})`}`);
}

function freeDisk(dir, env) {
  const floor = Number(env.FIN_SKEW_MIN_FREE_GB ?? MIN_FREE_GB);
  let at = dir;
  while (!existsSync(at)) at = dirname(at);
  const s = statfsSync(at);
  const free = (Number(s.bavail) * Number(s.bsize)) / 2 ** 30;
  if (free < floor) throw new MachineFault(`SKEW_NEXT_DISK: ${free.toFixed(1)} GB free under ${at}, below the ${floor} GB floor; clean up first`);
}

/** Builds the class `argv` names; returns (and prints last) the addon directory. `run` is the
 * step runner, `bindgen` finds the wasm-bindgen CLI and `sources` fingerprints `root`'s Rust
 * sources (tests pass stubs). The addon is built from this checkout, so it carries this
 * checkout's source stamp (#1103), taken before the build: the loader refuses it once the
 * sources move on, and the build is rerun. */
export async function buildSkewNext({ root, argv, env = process.env, run = spawnStep, bindgen = findBindgen, sources = sourcesNow, log = console.log }) {
  const cls = parseClass(argv);
  const out = join(skewNextDir(root, env), cls);
  freeDisk(out, env);
  const tool = bindgen(root, env);
  const addon = join(out, "addon");
  const stamp = sources(root);
  try {
    for (const s of steps(root, cls, out, tool)) run(s.cwd, { ...env, CARGO_TARGET_DIR: s.target }, s.cmd, s.args);
    const exe = process.platform === "win32" ? ".exe" : "";
    mkdirSync(addon, { recursive: true });
    for (const name of BINARIES) {
      // Copy then rename, so a server started meanwhile never sees a half-written binary.
      const tmp = join(addon, `.${name}${exe}.tmp`);
      copyFileSync(join(out, "target", "release", `${name}${exe}`), tmp);
      if (process.platform !== "win32") chmodSync(tmp, 0o755);
      renameSync(tmp, join(addon, `${name}${exe}`));
    }
    writeSourcesStamp(addon, stamp);
  } catch (e) {
    rmSync(out, { recursive: true, force: true });
    throw e;
  }
  log(`build-skew-next: built the ${cls} client one step ahead (served in n+1/): ${join(out, "client")}`);
  log(`build-skew-next: built the ${cls} server; FIN_NODE_BINARY_DIR=`);
  log(addon);
  return addon;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const root = rootArg();
  const argv = process.argv.slice(2);
  try {
    if (argv.includes("--clean")) {
      const dir = skewNextDir(root);
      rmSync(dir, { recursive: true, force: true });
      console.log(`build-skew-next: removed ${dir}`);
    } else await buildSkewNext({ root, argv });
  } catch (e) {
    console.log(e instanceof Refusal || /^SKEW_/.test(e.message) ? e.message : `SKEW_NEXT_FAILED: ${e.message}`);
    process.exitCode = e instanceof Interrupted ? 128 + (osConstants.signals[e.signal] ?? 0) : e instanceof MachineFault ? MACHINE_FAULT_EXIT : 1;
  }
}

// The pinned N-1 client build (arch D49, #317): the browser client of the commit that
// `third_party/skew-client.json` pins, one model schema step behind the tree, built from that
// commit's own sources (nothing is published to pin instead, and a lowered constant in today's
// tree is not older code).
//
//   node scripts/build-skew-client.mjs [--root <checkout>] [--clean]
//
// The pin is checked first (check-skew-pin.mjs). A null `commit` (the tree at firstClientSchema)
// builds nothing. Otherwise, under `<CARGO_TARGET_DIR>/skew-client/<commit>/`, never a default
// profile dir and never inside the checkout:
//   src/     `git worktree add --detach` of the commit; `pnpm install --frozen-lockfile --offline`
//            there, then that tree's `scripts/build-wasm.mjs` and `scripts/build-preview.mjs`;
//   target/  the old tree's own CARGO_TARGET_DIR;
//   built.json  written last: the commit and the dist's sha256.
// The result is `src/packages/preview/dist`. Every file the pin's `seam` names must carry its
// export names (`Name`, or `Class.member` of an exported class), and the dist must hash to
// `distSha256` when the pin records one. A second run only re-checks that. A failed build or
// check removes the worktree and the commit's directory. `--clean` removes every skew-client
// worktree and `<target>/skew-client/`. Every git call runs without the caller's GIT_* (a hook's
// GIT_DIR / GIT_INDEX_FILE would redirect it). A kill of this process alone (not its build step)
// leaves the worktree registered until the next run's drop() or `--clean` removes it. The CI pnpm store is seeded from the pin's lockfile
// before the offline install (`pnpm fetch` in the old tree), which is CI's job, not this script's.
// FIN_SKEW_CLIENT_ONLINE=1 installs online instead (still `--frozen-lockfile`, so the same
// packages, integrity-checked): the merge queue's machines check each package's age through their
// registry (pnpm's minimum-release-age), which needs metadata `pnpm fetch` does not cache, so an
// offline install fails there with ERR_PNPM_NO_OFFLINE_META (scripts/land-client-gates.mjs).
import { spawnSync } from "node:child_process";
import { pnpmSync } from "./run-pnpm.mjs";
import { constants as osConstants } from "node:os";
import { createHash } from "node:crypto";
import { existsSync, readdirSync, readFileSync, realpathSync, rmSync, statfsSync, writeFileSync } from "node:fs";
import { basename, dirname, isAbsolute, join, relative, resolve, sep } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { lockedVersion } from "./build-wasm.mjs";
import { wasmBindgenRoot } from "./cache-root.mjs";
import { check, readPin, withoutGitVars } from "./check-skew-pin.mjs";
import { rootArg } from "./walk.mjs";

export const DIST = "packages/preview/dist";
const PROFILE_DIRS = new Set(["debug", "release", "doc", "tmp", "build", "deps"]);
const MIN_FREE_GB = 25;

class Refusal extends Error {}

function git(root, args) {
  const r = spawnSync("git", args, { cwd: root, encoding: "utf8", env: withoutGitVars() });
  return { ok: r.status === 0, out: (r.stdout ?? "").trim(), err: (r.stderr ?? "").trim() };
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

/** The skew-client directory under `env.CARGO_TARGET_DIR`; refuses an unset target, a default
 * profile dir and a target inside the checkout. */
export function skewDir(root, env = process.env) {
  if (!env.CARGO_TARGET_DIR)
    throw new Refusal("SKEW_BUILD_TARGET: CARGO_TARGET_DIR is unset; the N-1 build goes under <CARGO_TARGET_DIR>/skew-client/, outside the checkout");
  const target = real(env.CARGO_TARGET_DIR);
  if (PROFILE_DIRS.has(basename(target)))
    throw new Refusal(`SKEW_BUILD_TARGET: CARGO_TARGET_DIR=${target} is a profile dir; point it at the target dir itself`);
  if (inside(target, real(root)))
    throw new Refusal(`SKEW_BUILD_TARGET: CARGO_TARGET_DIR=${target} is inside the checkout; use one outside it`);
  return join(target, "skew-client");
}

const escape = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/** Whether `text` exports `name` (a declaration or an `export { … }` list). */
function exportsName(text, name) {
  const n = escape(name);
  const decl = new RegExp(`^\\s*export\\s+(?:declare\\s+)?(?:default\\s+)?(?:abstract\\s+)?(?:class|interface|type|enum|const|let|var|(?:async\\s+)?function\\*?)\\s+${n}\\b`, "m");
  const list = new RegExp(`export\\s*(?:type\\s*)?\\{(?:[^}]*[\\s,])?(?:\\w+\\s+as\\s+)?${n}\\s*(?:,|\\})`);
  return decl.test(text) || list.test(text);
}

/** The body of `class Name { … }` in `text` (brace-matched), or null. */
function classBody(text, name) {
  const m = new RegExp(`\\bclass\\s+${escape(name)}\\b[^{]*\\{`).exec(text);
  if (!m) return null;
  let depth = 1;
  for (let i = m.index + m[0].length; i < text.length; i++) {
    if (text[i] === "{") depth++;
    else if (text[i] === "}" && --depth === 0) return text.slice(m.index + m[0].length, i);
  }
  return null;
}

/** Whether `cls` (a class, or any object) has `member` as a static, or on its prototype chain;
 * by property descriptor, so a getter is found without being run. */
function hasMember(cls, member) {
  for (let o = cls; o !== null && o !== Function.prototype && o !== Object.prototype; o = Object.getPrototypeOf(o))
    if (Object.getOwnPropertyDescriptor(o, member)) return true;
  for (let o = cls.prototype ?? null; o !== null && o !== Object.prototype; o = Object.getPrototypeOf(o))
    if (Object.getOwnPropertyDescriptor(o, member)) return true;
  return false;
}

/** The text check of a `.ts` entry (interfaces and types have no runtime value). */
function textHas(text, cls, member) {
  if (!exportsName(text, cls)) return false;
  if (!member) return true;
  const body = classBody(text, cls);
  return body !== null && new RegExp(`^\\s*(?:static\\s+)?(?:async\\s+)?(?:get\\s+|set\\s+)?\\*?${escape(member)}\\s*\\(`, "m").test(body);
}

/** Each `path: name` of `seam` that the tree at `src` does not carry. A `.js` entry is imported
 * (wasm-bindgen's fin_wasm.js imports without running init; tsc's output has relative imports
 * only) and checked on the module's exports; any other entry keeps the text check. */
export async function seamMissing(src, seam) {
  const missing = [];
  for (const [path, names] of Object.entries(seam)) {
    const file = join(src, path);
    const text = existsSync(file) ? readFileSync(file, "utf8") : null;
    let mod = null;
    let why = text === null ? " (file missing)" : "";
    if (text !== null && path.endsWith(".js")) {
      try {
        // The content hash keeps a re-check after a rebuild from reusing a cached module.
        mod = await import(`${pathToFileURL(file).href}?sha=${createHash("sha256").update(text).digest("hex")}`);
      } catch (e) {
        why = ` (import failed: ${e?.message ?? e})`;
      }
    }
    for (const name of names) {
      const [cls, member] = name.split(".");
      let ok;
      if (text === null || why) ok = false;
      else if (mod) {
        const value = Object.hasOwn(mod, cls) ? mod[cls] : undefined;
        ok = value !== undefined && (!member || ((typeof value === "function" || typeof value === "object") && value !== null && hasMember(value, member)));
      } else ok = textHas(text, cls, member);
      if (!ok) missing.push(`${path}: ${name}${why}`);
    }
  }
  return missing;
}

/** sha256 over the dist's files in path order: `<path>\0<sha256 of its bytes>\n` each. */
export function distSha256(dist) {
  const files = [];
  const walk = (dir) => {
    for (const e of readdirSync(dir, { withFileTypes: true })) {
      if (e.isDirectory()) walk(join(dir, e.name));
      else if (e.isFile()) files.push(relative(dist, join(dir, e.name)).split(sep).join("/"));
    }
  };
  walk(dist);
  const h = createHash("sha256");
  for (const f of files.sort()) h.update(`${f}\0${createHash("sha256").update(readFileSync(join(dist, f))).digest("hex")}\n`);
  return h.digest("hex");
}

async function verify(src, pin) {
  const missing = await seamMissing(src, pin.seam);
  if (missing.length)
    throw new Error(`SKEW_SEAM_MISSING: the build of ${pin.commit.slice(0, 12)} lacks the seam the skew rows drive: ${missing.join("; ")}`);
  const sha = distSha256(join(src, DIST));
  if (pin.distSha256 && sha !== pin.distSha256)
    throw new Error(`SKEW_DIST_SHA: ${DIST} of ${pin.commit.slice(0, 12)} hashes to ${sha}, the pin records ${pin.distSha256}`);
  return sha;
}

/** Removes the worktree at `src` (its registration too) and `out`. */
function drop(root, src, out) {
  if (existsSync(src)) git(root, ["worktree", "remove", "--force", src]);
  rmSync(out, { recursive: true, force: true });
  git(root, ["worktree", "prune"]);
}

function freeDisk(dir, env) {
  const floor = Number(env.FIN_SKEW_MIN_FREE_GB ?? MIN_FREE_GB);
  let at = dir;
  while (!existsSync(at)) at = dirname(at);
  const s = statfsSync(at);
  const free = (Number(s.bavail) * Number(s.bsize)) / 2 ** 30;
  if (free < floor) throw new Refusal(`SKEW_BUILD_DISK: ${free.toFixed(1)} GB free under ${at}, below the ${floor} GB floor; clean up first`);
}

/** A build step killed by a signal (Ctrl-C reaches the whole process group): the caller drops the
 * worktree, and the CLI exits 128 + the signal's number. */
export class Interrupted extends Error {
  constructor(signal) {
    super(`SKEW_BUILD_INTERRUPTED: a build step was killed by ${signal}`);
    this.signal = signal;
  }
}

/** Runs one build step: `pnpm` through `pnpmSync` (Windows quoting), a node step directly: the
 * Windows shell would join its command line unquoted, breaking a node under a path with spaces
 * (`C:\\Program Files\\nodejs`, #738). */
function step(cwd, env, cmd, args) {
  const options = { cwd, env, stdio: ["ignore", "inherit", "inherit"] };
  const r = cmd === "pnpm" ? pnpmSync(args, options) : spawnSync(cmd, args, options);
  if (r.signal) throw new Interrupted(r.signal);
  if (r.status !== 0) throw new Error(`SKEW_BUILD_FAILED: ${cmd} ${args.join(" ")} failed${r.error ? ` (${r.error.message})` : ` (exit ${r.status})`}`);
}

/** A wasm-bindgen binary's version, or null when it does not run. */
function bindgenVersion(path) {
  const r = spawnSync(path, ["--version"], { encoding: "utf8" });
  return /wasm-bindgen\s+(\S+)/.exec(r.stdout ?? "")?.[1] ?? null;
}

/**
 * The old tree's build environment: no GIT_*, its own target, its own tools root, no caller's
 * FIN_WASM_DIR or RUSTUP_TOOLCHAIN, and a caller's WASM_BINDGEN (HEAD's, which build-wasm.mjs
 * would take over any tools root) only when it is the old tree's locked version.
 */
export function oldTreeEnv(env, { target, tools, locked, versionOf = bindgenVersion }) {
  const child = { ...withoutGitVars(env), CARGO_TARGET_DIR: target, ...(tools ? { FIN_TOOLS_ROOT: tools } : {}) };
  delete child.FIN_WASM_DIR; // the old tree's dist/wasm, never a caller's override
  delete child.RUSTUP_TOOLCHAIN; // the old tree's rust-toolchain.toml decides
  if (child.WASM_BINDGEN && (locked === undefined || versionOf(child.WASM_BINDGEN) !== locked)) delete child.WASM_BINDGEN;
  return child;
}

/** Builds (or re-checks) the pinned client; returns the dist path, or null for a null pin. */
export async function buildSkewClient({ root, env = process.env, log = console.log }) {
  const findings = check(root);
  if (findings.length) throw new Refusal(findings.join("\n"));
  const { pin } = readPin(root);
  if (pin.commit === null) {
    log(`build-skew-client: no N-1 client: the tree is at firstClientSchema ${pin.firstClientSchema}; nothing to build`);
    return null;
  }
  const out = join(skewDir(root, env), pin.commit);
  const src = join(out, "src");
  const marker = join(out, "built.json");
  const dist = join(src, DIST);
  if (existsSync(marker)) {
    try {
      const sha = await verify(src, pin);
      let built = null;
      try {
        built = JSON.parse(readFileSync(marker, "utf8"));
      } catch {}
      if (built?.commit !== pin.commit || built?.distSha256 !== sha)
        throw new Error(`SKEW_DIST_SHA: the cached ${DIST} of ${pin.commit.slice(0, 12)} changed since it was built; rebuild it`);
    } catch (e) {
      drop(root, src, out);
      throw e;
    }
    log(`build-skew-client: cached ${dist}`);
    return dist;
  }
  drop(root, src, out);
  freeDisk(out, env);
  try {
    const add = git(root, ["worktree", "add", "--detach", src, pin.commit]);
    if (!add.ok) throw new Error(`SKEW_BUILD_FAILED: git worktree add: ${add.err}`);
    // No GIT_* (e.g. from a hook): the old tree's git calls work on its own worktree.
    // The old tree's own locked wasm-bindgen, from the shared versioned tools root.
    let tools;
    let locked;
    try {
      locked = lockedVersion(src, "wasm-bindgen");
      tools = wasmBindgenRoot({ root, env, version: locked });
    } catch {
      tools = env.FIN_TOOLS_ROOT; // no wasm-bindgen locked there: its build says what it needs
    }
    const child = oldTreeEnv(env, { target: join(out, "target"), tools, locked });
    step(src, child, "pnpm", ["install", "--frozen-lockfile", ...(env.FIN_SKEW_CLIENT_ONLINE === "1" ? [] : ["--offline"])]);
    step(src, child, process.execPath, ["scripts/build-wasm.mjs"]);
    step(src, child, process.execPath, ["scripts/build-preview.mjs"]);
    const sha = await verify(src, pin);
    writeFileSync(marker, JSON.stringify({ commit: pin.commit, distSha256: sha }, null, 2) + "\n");
  } catch (e) {
    drop(root, src, out);
    throw e;
  }
  log(`build-skew-client: built ${dist}`);
  return dist;
}

/** Removes every worktree under the skew-client dir and the dir itself. */
export function clean({ root, env = process.env }) {
  const dir = skewDir(root, env);
  const list = git(root, ["worktree", "list", "--porcelain"]);
  for (const line of list.out.split("\n"))
    if (line.startsWith("worktree ") && inside(real(line.slice(9)), dir)) git(root, ["worktree", "remove", "--force", line.slice(9)]);
  rmSync(dir, { recursive: true, force: true });
  git(root, ["worktree", "prune"]);
  console.log(`build-skew-client: removed ${dir}`);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const root = git(rootArg(), ["rev-parse", "--show-toplevel"]).out || rootArg();
  try {
    if (process.argv.includes("--clean")) clean({ root });
    else await buildSkewClient({ root });
  } catch (e) {
    console.log(e instanceof Refusal || /^SKEW_/.test(e.message) ? e.message : `SKEW_BUILD_FAILED: ${e.message}`);
    process.exitCode = e instanceof Interrupted ? 128 + (osConstants.signals[e.signal] ?? 0) : 1;
  }
}

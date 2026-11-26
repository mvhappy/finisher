// Where the repository's scripts keep what they cache or install for themselves (the
// dependency-age answers, the wasm-bindgen CLI, the preview harness's Electron copies): never
// inside the checkout (AGENTS.md: no `target/` in a worktree). One rule for all of them:
//
//   1. `CARGO_TARGET_DIR`, when it is set and lies outside the checkout (the per-worktree target
//      dir the build already uses, so a worktree's caches go when its target dir goes);
//   2. else `$XDG_CACHE_HOME/finisher`, when XDG_CACHE_HOME is an absolute path;
//   3. else the OS cache dir: `~/Library/Caches/finisher` (macOS),
//      `%LOCALAPPDATA%\finisher` (Windows), `~/.cache/finisher` (elsewhere).
//
// A candidate inside the checkout (links resolved) is skipped; if every one is (a home inside
// the checkout), the OS temp dir's `finisher-cache` is used. A relative `CARGO_TARGET_DIR` is
// taken from the checkout's root, as scripts/e2e/lib.mjs does (cargo itself takes it from the
// working directory).
//
// Only the first candidate belongs to one checkout; the others are shared by every checkout of
// the user, so what one checkout must not see another's change carries a per-checkout part
// there ([`checkoutPart`]), and what depends on a locked version carries the version
// ([`wasmBindgenRoot`]).
import { createHash } from "node:crypto";
import { existsSync, realpathSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { basename, dirname, isAbsolute, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

export const repoRoot = () => resolve(dirname(fileURLToPath(import.meta.url)), "..");

/** `path` absolute with its links resolved: its nearest existing ancestor's real path, the
 * rest appended (a target dir not made yet still resolves through a linked parent). */
export function realish(path) {
  const abs = resolve(path);
  const rest = [];
  let at = abs;
  while (!existsSync(at)) {
    const up = dirname(at);
    if (up === at) return abs;
    rest.unshift(basename(at));
    at = up;
  }
  try {
    return join(realpathSync(at), ...rest);
  } catch {
    return abs;
  }
}

/** True when `path` is `root` or lies below it, links resolved (a folder named `..x` is below). */
export function isInside(path, root) {
  const rel = relative(realish(root), realish(path));
  return rel === "" || (rel !== ".." && !rel.startsWith(`..${sep}`) && !isAbsolute(rel));
}

/** The cache root for a checkout at `root` under `env` (see the header), and whether it is
 * shared with other checkouts (anything but `CARGO_TARGET_DIR`). */
export function cacheRootOf({ root = repoRoot(), env = process.env, platform = process.platform } = {}) {
  const home = env.HOME || env.USERPROFILE || homedir();
  const candidates = [];
  if (env.CARGO_TARGET_DIR) candidates.push({ dir: resolve(root, env.CARGO_TARGET_DIR), shared: false });
  if (env.XDG_CACHE_HOME && isAbsolute(env.XDG_CACHE_HOME)) candidates.push({ dir: join(env.XDG_CACHE_HOME, "finisher"), shared: true });
  if (platform === "darwin") candidates.push({ dir: join(home, "Library", "Caches", "finisher"), shared: true });
  else if (platform === "win32") candidates.push({ dir: join(env.LOCALAPPDATA || join(home, "AppData", "Local"), "finisher"), shared: true });
  else candidates.push({ dir: join(home, ".cache", "finisher"), shared: true });
  return candidates.find((c) => !isInside(c.dir, root)) ?? { dir: join(tmpdir(), "finisher-cache"), shared: true };
}

/** The cache root's directory ([`cacheRootOf`]). */
export const cacheRoot = (opts = {}) => cacheRootOf(opts).dir;

/** A short name for the checkout at `root` (its real path hashed), for what must not be shared. */
export const checkoutId = (root = repoRoot()) => createHash("sha256").update(realish(root)).digest("hex").slice(0, 12);

/** `dir` under the cache root, with the checkout's id appended when the root is shared. */
export function checkoutPart(dir, { root = repoRoot(), env = process.env, platform } = {}) {
  const c = cacheRootOf({ root, env, platform });
  return c.shared ? join(c.dir, dir, checkoutId(root)) : join(c.dir, dir);
}

/** A cache file of the dependency-age checks, e.g. `crate-age-cache.json` (shared: publication
 * dates are facts, and the file is replaced by a rename). */
export const ageCachePath = (name, { root, env } = {}) => join(cacheRoot({ root, env }), name);

/** Where wasm-bindgen `version` is installed: `FIN_TOOLS_ROOT` when set, else
 * `<cache root>/tools/wasm-bindgen-<version>`, so checkouts locking different versions never
 * replace each other's. */
export const wasmBindgenRoot = ({ root, env = process.env, version }) =>
  env.FIN_TOOLS_ROOT ?? join(cacheRoot({ root, env }), "tools", `wasm-bindgen-${version}`);

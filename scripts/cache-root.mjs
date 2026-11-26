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
// A candidate inside the checkout is skipped; if every one is (a home inside the checkout), the
// OS temp dir's `finisher-cache` is used.
import { homedir, tmpdir } from "node:os";
import { dirname, isAbsolute, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

export const repoRoot = () => resolve(dirname(fileURLToPath(import.meta.url)), "..");

/** True when `path` is `root` or lies below it. */
export function isInside(path, root) {
  const rel = relative(resolve(root), resolve(path));
  return rel === "" || (!rel.startsWith("..") && !isAbsolute(rel));
}

/** The cache root for a checkout at `root` under `env` (see the header). */
export function cacheRoot({ root = repoRoot(), env = process.env, platform = process.platform } = {}) {
  const home = env.HOME || env.USERPROFILE || homedir();
  const candidates = [];
  if (env.CARGO_TARGET_DIR) candidates.push(resolve(root, env.CARGO_TARGET_DIR));
  if (env.XDG_CACHE_HOME && isAbsolute(env.XDG_CACHE_HOME)) candidates.push(join(env.XDG_CACHE_HOME, "finisher"));
  if (platform === "darwin") candidates.push(join(home, "Library", "Caches", "finisher"));
  else if (platform === "win32") candidates.push(join(env.LOCALAPPDATA || join(home, "AppData", "Local"), "finisher"));
  else candidates.push(join(home, ".cache", "finisher"));
  return candidates.find((c) => !isInside(c, root)) ?? join(tmpdir(), "finisher-cache");
}

/** A cache file of the dependency-age checks, e.g. `crate-age-cache.json`. */
export const ageCachePath = (name, { root, env } = {}) => join(cacheRoot({ root, env }), name);

/** Where build tools are installed (`FIN_TOOLS_ROOT` overrides it): `<cache root>/tools`. */
export const toolsRoot = ({ root, env = process.env } = {}) => env.FIN_TOOLS_ROOT ?? join(cacheRoot({ root, env }), "tools");

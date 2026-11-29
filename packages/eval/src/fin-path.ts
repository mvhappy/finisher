// The configured `fin`'s directory on the eval server's `PATH` (#831).
//
// A CLI session's `PATH` is the user's login `PATH` followed by the server's own (finisherd's
// `mergePath`, `apps/finisherd/src/sandbox/login-path.ts`), and a checkout's `fin` is in a target
// directory no login shell has: without this every session finds no `fin`.
import { realpathSync } from "node:fs";
import { delimiter, dirname } from "node:path";

/** `p` with its links resolved, or `p` itself when it cannot be (a `fin` not built yet). */
export const realOr = (p: string): string => {
  try {
    return realpathSync(p);
  } catch {
    return p;
  }
};

/**
 * `path` with the configured `fin`'s real directory first, once. Real, so a target directory
 * reached through a link is the one the session sandbox grants (finisherd's `pathThroughGrants`,
 * `apps/finisherd/src/agent/sandbox-toolchain.ts`, keeps only entries inside a grant).
 */
export function finOnPath(fin: string, path: string | undefined): string {
  const dir = dirname(realOr(fin));
  return [dir, ...(path ?? "").split(delimiter).filter((e) => e !== "" && e !== dir)].join(delimiter);
}

/**
 * `env` with its `PATH` led by `fin`'s directory, in place. The key is found whatever its case
 * (Windows names it `Path`, and a copy of `process.env` is a plain object, no longer
 * case-insensitive); the first such key keeps the value and any other spelling is deleted, so a
 * child never gets two.
 */
export function putFinOnPath(env: Record<string, string | undefined>, fin: string): void {
  const keys = Object.keys(env).filter((k) => k.toUpperCase() === "PATH");
  const key = keys[0] ?? "PATH";
  const value = keys.map((k) => env[k]).find((v) => v !== undefined && v !== "");
  for (const k of keys) delete env[k];
  env[key] = finOnPath(fin, value);
}

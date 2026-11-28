// Whether a CLI session finds the configured `fin` (#831).
//
// A Claude Code or Codex session runs `fin` by name. Its `PATH` is the user's login `PATH`
// followed by the eval server's own entries the login one lacks (finisherd's `mergePath`,
// `apps/finisherd/src/sandbox/login-path.ts`), and the server's own `PATH` leads with the
// configured `fin`'s directory (`server.ts` `finOnPath`). The plan checks the result: a session
// whose `PATH` finds no `fin`, or another `fin` first (one installed on the login `PATH`), would
// score as a task failure what is infra, so that is refused before any session starts.
import { spawnSync } from "node:child_process";
import { accessSync, constants, realpathSync, statSync } from "node:fs";
import { delimiter, join } from "node:path";
import { finOnPath } from "./server.ts";

/** finisherd's `mergePath`: the login `PATH`, then the server's own entries it lacks. */
export function sessionPath(login: string | undefined, own: string | undefined): string | undefined {
  if (login === undefined) return own;
  const first = login.split(delimiter);
  const rest = (own ?? "").split(delimiter).filter((e) => e !== "" && !first.includes(e));
  return [...first, ...rest].join(delimiter);
}

/** The user's login-shell `PATH` (POSIX; `undefined` when it cannot be read or elsewhere). */
export function loginPath(env: Readonly<Record<string, string | undefined>> = process.env): string | undefined {
  if (process.platform === "win32") return undefined;
  const r = spawnSync(env.SHELL || "/bin/sh", ["-lc", 'printf %s "$PATH"'], { encoding: "utf8", timeout: 10_000, stdio: ["ignore", "pipe", "ignore"] });
  return r.status === 0 && r.stdout !== "" ? r.stdout : undefined;
}

const exe = process.platform === "win32" ? "fin.exe" : "fin";

/** The first executable `fin` on `path`, or `undefined`. */
function which(path: string | undefined): string | undefined {
  for (const dir of (path ?? "").split(delimiter)) {
    if (dir === "") continue;
    const p = join(dir, exe);
    try {
      if (!statSync(p).isFile()) continue;
      accessSync(p, constants.X_OK);
      return p;
    } catch {
      // not here
    }
  }
  return undefined;
}

const real = (p: string): string => {
  try {
    return realpathSync(p);
  } catch {
    return p;
  }
};

/**
 * `undefined` when a session's `PATH` finds `fin` (the configured binary) first; otherwise the
 * `EVAL_NO_FIN` refusal. `o.login` and `o.path` stand in for the login `PATH` and the server's
 * environment `PATH` (tests); by default they are read.
 */
export function finReach(fin: string, o: { readonly login?: string | undefined; readonly path?: string | undefined } = {}): string | undefined {
  const login = "login" in o ? o.login : loginPath();
  const own = finOnPath(fin, "path" in o ? o.path : process.env.PATH);
  const found = which(sessionPath(login, own));
  if (found !== undefined && real(found) === real(fin)) return undefined;
  const what = found === undefined ? "finds no fin" : `finds ${found} first`;
  return `EVAL_NO_FIN: a session's PATH (the login PATH, then the server's) ${what}, not the configured ${fin}: remove the other fin from the login PATH, or build fin (cargo build --release -p fin)`;
}

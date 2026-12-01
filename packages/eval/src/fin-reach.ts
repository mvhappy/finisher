// Whether a CLI session finds the configured `fin` (#831).
//
// A Claude Code or Codex session runs `fin` by name. Its `PATH` is the user's login `PATH`
// followed by the eval server's own entries the login one lacks, and the server's own `PATH`
// leads with the configured `fin`'s directory (`fin-path.ts`). The plan checks the result: a
// session whose `PATH` finds no `fin`, or another `fin` first (one installed on the login
// `PATH`), would score as a task failure what is infra, so that is refused before any session
// starts. The login `PATH` is read with finisherd's own reader and merged with its own
// `mergePath` (`apps/finisherd/src/sandbox/login-path.ts`, imported as is), run with the server's
// environment as its parent, so the check sees what the server's sessions get: the interactive
// login shell's answer first (`.zshrc` included), absolute entries only.
// Importing finisherd source into packages/eval is deliberate (no gate forbids it): the module
// imports only node: built-ins, and a copy would drift from what finisherd's sessions do.
import { accessSync, constants, statSync } from "node:fs";
import { delimiter, join } from "node:path";
import { mergePath, resolveLoginPath } from "../../../apps/finisherd/src/sandbox/login-path.ts";
import { realOr } from "./fin-path.ts";

type Env = Readonly<Record<string, string | undefined>>;
type LoginRead = (parent: Env) => Promise<string | undefined>;

const finisherdRead: LoginRead = (parent) => resolveLoginPath({ parent: { ...parent } });
let read: LoginRead = finisherdRead;

/**
 * Replaces how the login `PATH` is read (tests: a fake CLI's plan then neither depends on nor
 * spawns the developer's own login shell); returns what puts finisherd's reader back.
 */
export function setLoginPathRead(f: LoginRead): () => void {
  read = f;
  return () => {
    read = finisherdRead;
  };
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

const pathOf = (env: Env): string | undefined => Object.entries(env).find(([k]) => k.toUpperCase() === "PATH")?.[1];

/**
 * `undefined` when a session's `PATH` finds `fin` (the configured binary) first; otherwise the
 * `EVAL_NO_FIN` refusal. `serverEnv` is the eval server's environment (`server.ts` `serverEnv`:
 * `fin`'s directory already leads its `PATH`), the parent of the login shell finisherd asks.
 */
export async function finReach(fin: string, serverEnv: Env): Promise<string | undefined> {
  // finisherd's reader unrefs its shell, pipe and timer (a daemon's loop stays alive anyway); the
  // eval CLI has nothing else alive while it waits, so a held timer keeps Node from exiting
  // before the answer, with `unsettled top-level await` (exit 13) and no plan printed.
  const alive = setInterval(() => {}, 1 << 30);
  let login: string | undefined;
  try {
    login = await read(serverEnv);
  } finally {
    clearInterval(alive);
  }
  const found = which(mergePath(login, pathOf(serverEnv)));
  if (found !== undefined && realOr(found) === realOr(fin)) return undefined;
  const what = found === undefined ? "finds no fin" : `finds ${found} first`;
  return `EVAL_NO_FIN: a session's PATH (the login PATH, then the server's) ${what}, not the configured ${fin}: remove the other fin from the login PATH, or build fin (cargo build --release -p fin)`;
}

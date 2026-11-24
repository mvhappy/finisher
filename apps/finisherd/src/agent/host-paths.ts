// Host-absolute path rules (owner decision 2026-11-24, #672): a rule command naming one file by
// its host path, `tool:<Tool>(<path>)` with no `*`, whose path is posix-absolute (`/…`), a
// Windows drive path (`C:/…`, or `C:\…` as a tool spells it) or UNC (`//host/share/…`, `\\…`).
// Such a rule cannot travel: the path is this machine's (and leaks its layout), so a remembered
// card naming one offers no `project` scope (`remember-scopes.ts` `scopesOf`); the stored-rule
// flags reuse it later. Pure: no file is looked at. Shell commands (`tool:Bash(…)`, text, not a
// path) are none: `remember-scopes.ts` judges them on their own.
import { SHELL_TOOLS } from "./shell-tools.ts";

const PATH_RULE = /^tool:([^(]+)\((.*)\)$/s;
const ABSOLUTE = /^(?:[/\\]|[A-Za-z]:[/\\])/;

/** The path of a host-absolute path rule (module docs), else `undefined`. */
export function hostPathOf(command: string): string | undefined {
  if (command.includes("*")) return undefined;
  const m = PATH_RULE.exec(command);
  if (m === null || SHELL_TOOLS.includes(m[1]!)) return undefined;
  const path = m[2]!;
  return ABSOLUTE.test(path) ? path : undefined;
}

/** Whether `path` (host-absolute) lies in session `sessionId`'s workspace: it holds `/workspace/<sessionId>/`, or ends in `/workspace/<sessionId>`. */
export function inSessionWorkspace(path: string, sessionId: string): boolean {
  if (sessionId === "") return false;
  const p = path.replaceAll("\\", "/");
  const seg = `/workspace/${sessionId}`;
  return p.includes(`${seg}/`) || p.endsWith(seg);
}

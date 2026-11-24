// Host paths in rule commands (owner decision 2026-11-24, #672). A host path is this machine's: a
// rule holding one cannot travel (it lifts nothing elsewhere and leaks the host's layout), so a
// card naming one offers no `project` scope (`remember-scopes.ts` `scopesOf`). Pure: no file is
// looked at.
//
// - `hostPathOf`: a host-absolute path rule as a card remembers it, `tool:<Tool>(<path>)` with no
//   `*`, whose path is posix-absolute (`/…`), a Windows drive path (`C:/…`, or `C:\…` as a tool
//   spells it) or UNC (`//host/share/…`, `\\…`). Shell commands (`tool:Bash(…)`, text, not a
//   path) are none: `remember-scopes.ts` judges them on their own.
// - `hostPathRule`: the same, and a pattern whose fixed prefix (before its first `*`) is
//   host-absolute (`tool:Read(/home/u/*.key)`), for rules written by hand (the stored-rule flags).
// - `hostPathsIn`: the possible host paths of a text card's text (an MCP tool's command, a fetched
//   URL, a prompt): every whitespace- or quote-separated token holding a `/` or `\`, once URLs of
//   another scheme than `file:` (any case) are set aside. Strict on purpose (#672 re-check B1): a
//   path may follow any separator (`path:/etc`, `a;/etc`, `>/etc`, `*/home`), so any slash counts;
//   a relative `a/b` loses `project` too, which only narrows.
import { SHELL_TOOLS } from "./shell-tools.ts";

const PATH_RULE = /^tool:([^(]+)\((.*)\)$/s;
const ABSOLUTE = /^(?:[/\\]|[A-Za-z]:[/\\])/;
const URL = /[A-Za-z][A-Za-z0-9+.-]*:\/\/[^\s'"`]*/g;

/** A `tool:<Tool>(<argument>)` command's tool and argument, unless the tool is a shell. */
function argumentOf(command: string): string | undefined {
  const m = PATH_RULE.exec(command);
  return m === null || SHELL_TOOLS.includes(m[1]!) ? undefined : m[2]!;
}

/** The path of a host-absolute path rule with no `*` (module docs), else `undefined`. */
export function hostPathOf(command: string): string | undefined {
  if (command.includes("*")) return undefined;
  const path = argumentOf(command);
  return path !== undefined && ABSOLUTE.test(path) ? path : undefined;
}

/** The path or pattern of a host-absolute path rule, `*` allowed after a host-absolute prefix (module docs). */
export function hostPathRule(command: string): string | undefined {
  const path = argumentOf(command);
  if (path === undefined) return undefined;
  const star = path.indexOf("*");
  return ABSOLUTE.test(star < 0 ? path : path.slice(0, star)) ? path : undefined;
}

/** The host-path tokens of a text (module docs), in order. */
export function hostPathsIn(text: string): string[] {
  const rest = text.replace(URL, (u) => (/^file:/i.test(u) ? u : " "));
  return rest.split(/[\s'"`]+/).filter((token) => /[/\\]/.test(token));
}

/** Whether `path` (host-absolute) lies in session `sessionId`'s workspace: it holds `/workspace/<sessionId>/`, or ends in `/workspace/<sessionId>`. */
export function inSessionWorkspace(path: string, sessionId: string): boolean {
  if (sessionId === "") return false;
  const p = path.replaceAll("\\", "/");
  const seg = `/workspace/${sessionId}`;
  return p.includes(`${seg}/`) || p.endsWith(seg);
}

// Workspace-relative card names for the built-in loop's workspace tools (#371 review; spec
// agent §9.1, no host path reaches a session). The path rules name a hit by the path the kernel
// resolves it to (`tool:<Tool>(<real path>)`, `path-rules.ts` "Lifts"), and that name is what a
// remembered allow must hold to lift the next identical call. A session can read its own cards
// (`agent.approval.list`, its `approval` nodes), so a built-in card names the path relative to
// the workspace instead, and says which root it is relative to (`Subject.workspace`):
//
// - `relativeName` turns the decided name into the card's: a path at or under the workspace's
//   real path (`real`) or its configured spelling (`given`, `<project>/workspace/<session>`)
//   becomes relative (`.` for the workspace itself); a name with no absolute path stays as it
//   is (nothing to hide); one whose path lies outside both is `undefined` (the caller names the
//   request by its own input and offers no remember).
// - `decidedName` is its inverse, for `remember.ts`: the workspace root joined back on, so the
//   remembered rule is exactly the decided name the card was made from. The real root is
//   resolved again at remember time; a workspace whose links changed since remembers a rule
//   that lifts nothing (the next call asks again: fail safe).
import { realpathSync } from "node:fs";
import { isAbsolute, sep } from "node:path";

export type WorkspaceRoot = "real" | "given";

const NAME = /^(tool:[^(]*)\((.*)\)$/s;

/** `path` relative to `root` (`.` for the root itself), or undefined when it lies outside. */
function under(path: string, root: string): string | undefined {
  const base = root.endsWith(sep) && root.length > 1 ? root.slice(0, -1) : root;
  if (path === base || path === `${base}${sep}`) return ".";
  return path.startsWith(`${base}${sep}`) ? path.slice(base.length + 1) : undefined;
}

/** The real path of the workspace spelled `given`, else `given` itself (module docs). */
export function realWorkspace(given: string): string {
  try {
    return realpathSync(given);
  } catch {
    return given;
  }
}

/** The card's name for decided name `command` (module docs). */
export function relativeName(command: string, given: string, real = realWorkspace(given)): { readonly command: string; readonly workspace?: WorkspaceRoot } | undefined {
  const m = NAME.exec(command);
  if (m === null || !isAbsolute(m[2]!)) return { command };
  for (const [root, at] of [["real", real], ["given", given]] as const) {
    const rel = under(m[2]!, at);
    if (rel !== undefined) return { command: `${m[1]}(${rel})`, workspace: root };
  }
  return undefined;
}

/** The decided name a card named `command` relative to `root` was made from (module docs). */
export function decidedName(command: string, root: WorkspaceRoot, given: string): string | undefined {
  const m = NAME.exec(command);
  if (m === null || isAbsolute(m[2]!)) return undefined;
  const base = root === "real" ? realWorkspace(given) : given;
  const trimmed = base.endsWith(sep) && base.length > 1 ? base.slice(0, -1) : base;
  return `${m[1]}(${m[2] === "." ? trimmed : `${trimmed}${sep}${m[2]}`})`;
}

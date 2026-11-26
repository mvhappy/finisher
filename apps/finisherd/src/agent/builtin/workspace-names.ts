// Workspace-relative card names for the built-in loop's workspace tools (#371 review; spec
// agent §9.1, no host path reaches a session). The path rules name a hit by the path the kernel
// resolves it to (`tool:<Tool>(<real path>)`, `path-rules.ts` "Lifts"), and that name is what a
// remembered allow must hold to lift the next identical call. A session can read its own cards
// (`agent.approval.list`, its `approval` nodes), so a built-in card names the path relative to
// the workspace instead, and says which root it is relative to (`Subject.workspace`):
//
// - `relativeName` turns the decided name into the card's: a path at or under the workspace's
//   real path (`real`, as the decision's path job resolved it, the rules' view; #530: never
//   resolved on the event loop, and without it only the configured spelling counts) or its configured
//   spelling (`given`, `<project>/workspace/<session>`), compared as the file system folds names
//   (`foldFor`; on Windows both sides with `/`, as the rules spell names), becomes relative, spelled as the tool's input is (`./a/b`, with `/` on every
//   OS, `.` for the workspace itself, so a folder `~` never reads as the home); a name with no absolute path stays as it
//   is (nothing to hide); one whose path lies outside both is `undefined` (the caller names the
//   request by its own input and offers no remember).
// - `decidedName` is its inverse, for `remember.ts`: the workspace root joined back on, spelled
//   as the rules spell a name (on Windows with `/`, `path-rules.ts` `targetOf`, #485, which
//   `RuleCommand` accepts), so the
//   remembered rule is exactly the decided name the card was made from. The real root is
//   resolved again at answer time, off the event loop (`remember.ts` `portableNowOf`); a
//   workspace whose links changed since remembers a rule that lifts nothing (the next call asks
//   again: fail safe), and one that did not resolve remembers nothing.
import { posix, win32 } from "node:path";
import { foldFor } from "../cli-kernel.ts";
import { rulePath } from "../rule-path.ts";

export type WorkspaceRoot = "real" | "given";

const NAME = /^(tool:[^(]*)\((.*)\)$/s;

/** The path syntax of `platform` (a test names another OS's). */
const pathsOf = (platform: NodeJS.Platform) => (platform === "win32" ? win32 : posix);

/**
 * `path` relative to `root`, spelled as the tool's input is (`./a/b` with `/` on every OS, `.`
 * for the root itself), or undefined when it lies outside; compared as the file system folds names.
 */
function under(given: string, at: string, platform: NodeJS.Platform): string | undefined {
  // Windows: compared and sliced with `/` on both sides, as the rules spell a name (`targetOf`, #485).
  const slash = (x: string) => (platform === "win32" ? x.replaceAll("\\", "/") : x);
  const sep = platform === "win32" ? "/" : pathsOf(platform).sep;
  const path = slash(given);
  const root = slash(at);
  const fold = foldFor(platform);
  const base = root.endsWith(sep) && root.length > 1 ? root.slice(0, -1) : root;
  if (fold(path) === fold(base) || fold(path) === fold(`${base}${sep}`)) return ".";
  const head = path.slice(0, base.length);
  if (path[base.length] !== sep || fold(head) !== fold(base) || path.length <= base.length + 1) return undefined;
  return `./${path.slice(base.length + 1).split(sep).join("/")}`;
}

/** The card's name for decided name `command` (module docs); `real` undefined: under `given` only. */
export function relativeName(command: string, given: string, real: string | undefined, platform: NodeJS.Platform = process.platform): { readonly command: string; readonly workspace?: WorkspaceRoot } | undefined {
  const m = NAME.exec(command);
  if (m === null || !pathsOf(platform).isAbsolute(m[2]!)) return { command };
  for (const [root, at] of [["real", real], ["given", given]] as const) {
    if (at === undefined) continue;
    const rel = under(m[2]!, at, platform);
    if (rel !== undefined) return { command: `${m[1]}(${rel})`, workspace: root };
  }
  return undefined;
}

/** The decided name a card named `command` relative to `root` was made from, spelled as the rules spell it (module docs); undefined for `real` without the real path. */
export function decidedName(command: string, root: WorkspaceRoot, given: string, platform: NodeJS.Platform = process.platform, real?: string): string | undefined {
  const { isAbsolute } = pathsOf(platform);
  // Windows: `/`, as the rules spell a name (`targetOf`, #485) and `RuleCommand` accepts.
  const sep = platform === "win32" ? "/" : pathsOf(platform).sep;
  const m = NAME.exec(command);
  if (m === null || isAbsolute(m[2]!)) return undefined;
  const raw = root === "real" ? real : given;
  if (raw === undefined) return undefined;
  const base = rulePath(raw, platform);
  const trimmed = base.endsWith(sep) && base.length > 1 ? base.slice(0, -1) : base;
  const rel = m[2]!.startsWith("./") ? m[2]!.slice(2) : m[2]!;
  return `${m[1]}(${rel === "." ? trimmed : `${trimmed}${sep}${rel.split("/").join(sep)}`})`;
}

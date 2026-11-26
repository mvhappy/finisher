// The path texts of the deny and ask rules a file-tool decision applies, and the real path of
// each one's folder, from one wait (`path-rules.ts` module docs, "Portable denies" and "Cost";
// #717). Split from `path-rules.ts`.
//
// - **Texts.** A rule's path text is as written; for a remembered portable deny it is its project
//   folder's real path and the rest, expanded exactly (`expandPortable`). A project folder that
//   fails or does not answer in time is `{late}` (the rule holds for its family, as a late rule
//   folder), one holding a `*` `UNMAPPED` (a mapped root's, and the workspace's below, `{late}`
//   instead: #770, #763 O3). The expansion starts with an absolute path and ends in
//   a named segment (contracts `PortableCommand`), so `lexicalOf`'s trim never changes it; one it
//   would change is held as late, never matched trimmed.
// - **One wait.** The project folders and every rule's folder are resolved in one
//   `resolveFolders` call, so a cold cache costs one `RESOLVE_WAIT_MS`, not two. A portable
//   deny's folder is asked under its project folder *as given*: `realpath` resolves every
//   component, so that folder's real path is the one of the same folder under the project's real
//   path, which the expansion names (the rest has no `.` or `..` segment, `PortableCommand`). A
//   project folder spelled with a `*`, `.` or `..` segment is the exception: its deny's folder is
//   asked once the expansion is known (a second wait, for those rules alone).
// - **`${workspace}` denies** (#687 P4, #671) are bound to no project folder: matched at decision
//   time against the requesting session's workspace (`cwd`, as `path-rules.ts` takes it), their
//   token replaced by its real path (`expandPortable`) and their folder asked in the same one
//   wait. They fail closed: a workspace that does not resolve is `{late}`; with none known the
//   request does not normalise, so it meets every rule of its family already; one whose real
//   path holds a `*` is `{late}` too (#763 O3), never matching nothing unseen. Its token is also
//   replaced by the workspace's given spelling (`RuleWorkspace.given`, normalised, never
//   resolved) as the folder's alias, as a relative rule's folder is (#763 O2), so a read spelled
//   through a `<project>/workspace` re-pointed mid-session still meets it. The stated residual:
//   such a deny covers each session's own workspace, not one session reaching another session's
//   folder by its absolute path.
// - **`${folder:<id>}` and `${library:<id>}` denies** (#687 P5) are bound to their root's registered
//   folder (`rule-layers.ts`; one not mapped here never reaches this) and expanded like a
//   `${project}` deny, with one difference: a root that fails to resolve (an unplugged NAS) is
//   matched at its registered path (owner question 3, as recommended), not held late; one that does
//   not answer in time, or whose real path holds a `*` (#770), is `{late}`.
import { portableRootIdOf, portableTokenOf, type Rule } from "@finisher/contracts";
import type { PathEnv } from "./cli-kernel.ts";
import { resolveFolders } from "./path-folders.ts";
import { expandPortable, isWorkspaceDeny, portableDirOf } from "./portable-names.ts";

/** A `${project}` deny whose project's real path holds a `*` (`portable-names.ts`): it matches nothing (a root's or the workspace's is held late instead, #770, #763). */
export const UNMAPPED = Symbol("unmapped");
export type RuleText = string | { readonly late: string } | typeof UNMAPPED;

/** A folder text its deny's folder cannot be asked under (module docs, "One wait"). */
const ODD = /\*|(?:^|[\\/])\.{1,2}(?:[\\/]|$)/;

/** A path rule's path argument (`tool:<…>(<path>)`; `path-rules.ts` `split`). */
const pathOf = (command: string): string => command.slice(command.indexOf("(") + 1, -1);

/** Each rule's text, its lexical split, and its split's folder's real path (undefined: no folder, or none answered in time). */
export interface RuleFolders<L> {
  readonly texts: readonly RuleText[];
  readonly lexical: readonly (L | undefined)[];
  readonly real: readonly (string | null | undefined)[];
}

/** The requesting session's workspace as `path-rules.ts` takes it (`cwdOf`): its real path, whether it resolved, and its given spelling (normalised lexically). */
export interface RuleWorkspace {
  readonly cwd: string | undefined;
  readonly resolved: boolean;
  readonly given?: string | undefined;
}

/** A `${workspace}` deny's text under the session's workspace (module docs); a `*` in its real path holds it late (#763 O3). */
function workspaceText(r: Rule, ws: RuleWorkspace | undefined): RuleText {
  const cwd = ws?.cwd;
  if (cwd === undefined || ws?.resolved !== true) return { late: cwd ?? "workspace" };
  const x = expandPortable(r, cwd);
  if (x === undefined) return { late: cwd };
  const path = pathOf(x.command);
  return path === path.trim() ? path : { late: cwd };
}

/** A `${workspace}` deny's text under the workspace's given spelling, when that differs (#763 O2): matched as a relative rule's alias is. */
function givenText(r: Rule, ws: RuleWorkspace | undefined): string | undefined {
  const given = ws?.given;
  if (given === undefined || given === ws?.cwd) return undefined;
  const x = expandPortable(r, given);
  const path = x === undefined ? undefined : pathOf(x.command);
  return path === undefined || path !== path.trim() ? undefined : path;
}

/**
 * The texts, splits and folders of `rules` (module docs). `lex` splits a text at its folder
 * (`path-rules.ts` `lexicalCached`); without it (a request whose path does not normalise) only
 * the texts are known. `ws`: the requesting session's workspace, for `${workspace}` denies.
 */
export async function ruleFolders<L extends { readonly folder: string | undefined }>(rules: readonly Rule[], env: PathEnv, lex: ((text: string, alias?: string) => L) | undefined, ws?: RuleWorkspace): Promise<RuleFolders<L>> {
  const bound = rules.map((r) => portableDirOf(r));
  const own = rules.map((r): RuleText | undefined => (isWorkspaceDeny(r) ? workspaceText(r, ws) : undefined));
  const alias = rules.map((r, i) => (typeof own[i] === "string" ? givenText(r, ws) : undefined));
  const early = rules.map((r, i) => {
    const dir = bound[i];
    const o = own[i];
    if (lex === undefined) return undefined;
    if (o !== undefined) return typeof o === "string" ? lex(o, alias[i]).folder : undefined;
    if (dir === undefined) return lex(pathOf(r.command)).folder;
    return ODD.test(dir) ? undefined : lex(dir + pathOf(r.command).slice(portableTokenOf(r.command).length)).folder;
  });
  const asked = new Set([...bound, ...early].flatMap((f) => (f === undefined ? [] : [f])));
  const found = asked.size === 0 ? new Map<string, string | null | undefined>() : await resolveFolders(asked, env);
  const texts = rules.map((r, i): RuleText => {
    const dir = bound[i];
    const o = own[i];
    if (o !== undefined) return o;
    if (dir === undefined) return pathOf(r.command);
    // A mapped root that fails to resolve is matched at its registered path (module docs, P5).
    const isRoot = portableRootIdOf(r.command) !== undefined;
    const root = found.get(dir) ?? (found.get(dir) === null && isRoot ? dir : undefined);
    if (root === undefined || root === null) return { late: dir };
    const x = expandPortable(r, root);
    // A `*` in the real path: a project's deny matches nothing (P1); a mapped root's is held late (#770, as #763 O3).
    if (x === undefined) return isRoot ? { late: dir } : UNMAPPED;
    const path = pathOf(x.command);
    return path === path.trim() ? path : { late: dir };
  });
  const lexical = texts.map((t, i) => (lex === undefined || typeof t !== "string" ? undefined : lex(t, alias[i])));
  // A portable deny's folder not asked with the rest: asked now, for those rules alone.
  const rest = new Set(lexical.flatMap((l, i) => (l?.folder !== undefined && bound[i] !== undefined && early[i] === undefined ? [l.folder] : [])));
  const more = rest.size === 0 ? undefined : await resolveFolders(rest, env);
  const real = lexical.map((l, i) => {
    if (l?.folder === undefined) return undefined;
    const e = early[i];
    return bound[i] === undefined ? found.get(l.folder) : e !== undefined ? found.get(e) : more?.get(l.folder);
  });
  return { texts, lexical, real };
}

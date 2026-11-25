// The path texts of the deny and ask rules a file-tool decision applies, and the real path of
// each one's folder, from one wait (`path-rules.ts` module docs, "Portable denies" and "Cost";
// #717). Split from `path-rules.ts`.
//
// - **Texts.** A rule's path text is as written; for a remembered portable deny it is its project
//   folder's real path and the rest, expanded exactly (`expandPortable`). A project folder that
//   fails or does not answer in time is `{late}` (the rule holds for its family, as a late rule
//   folder), one holding a `*` `UNMAPPED`. The expansion starts with an absolute path and ends in
//   a named segment (contracts `PortableCommand`), so `lexicalOf`'s trim never changes it; one it
//   would change is held as late, never matched trimmed.
// - **One wait.** The project folders and every rule's folder are resolved in one
//   `resolveFolders` call, so a cold cache costs one `RESOLVE_WAIT_MS`, not two. A portable
//   deny's folder is asked under its project folder *as given*: `realpath` resolves every
//   component, so that folder's real path is the one of the same folder under the project's real
//   path, which the expansion names (the rest has no `.` or `..` segment, `PortableCommand`). A
//   project folder spelled with a `*`, `.` or `..` segment is the exception: its deny's folder is
//   asked once the expansion is known (a second wait, for those rules alone).
import type { Rule } from "@finisher/contracts";
import type { PathEnv } from "./cli-kernel.ts";
import { resolveFolders } from "./path-folders.ts";
import { expandPortable, portableDirOf } from "./portable-names.ts";

/** A portable rule of a project whose real path holds a `*` (`portable-names.ts`): it matches nothing. */
export const UNMAPPED = Symbol("unmapped");
export type RuleText = string | { readonly late: string } | typeof UNMAPPED;

/** The root token (contracts `PORTABLE_PROJECT`). */
const TOKEN = "${project}";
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

/**
 * The texts, splits and folders of `rules` (module docs). `lex` splits a text at its folder
 * (`path-rules.ts` `lexicalCached`); without it (a request whose path does not normalise) only
 * the texts are known.
 */
export async function ruleFolders<L extends { readonly folder: string | undefined }>(rules: readonly Rule[], env: PathEnv, lex: ((text: string) => L) | undefined): Promise<RuleFolders<L>> {
  const bound = rules.map((r) => portableDirOf(r));
  const early = rules.map((r, i) => {
    const dir = bound[i];
    if (lex === undefined) return undefined;
    if (dir === undefined) return lex(pathOf(r.command)).folder;
    return ODD.test(dir) ? undefined : lex(dir + pathOf(r.command).slice(TOKEN.length)).folder;
  });
  const asked = new Set([...bound, ...early].flatMap((f) => (f === undefined ? [] : [f])));
  const found = asked.size === 0 ? new Map<string, string | null | undefined>() : await resolveFolders(asked, env);
  const texts = rules.map((r, i): RuleText => {
    const dir = bound[i];
    if (dir === undefined) return pathOf(r.command);
    const root = found.get(dir);
    if (root === undefined || root === null) return { late: dir };
    const x = expandPortable(r, root);
    if (x === undefined) return UNMAPPED;
    const path = pathOf(x.command);
    return path === path.trim() ? path : { late: dir };
  });
  const lexical = texts.map((t) => (lex === undefined || typeof t !== "string" ? undefined : lex(t)));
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

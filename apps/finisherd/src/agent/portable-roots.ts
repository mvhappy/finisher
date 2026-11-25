// The `${folder:<id>}` and `${library:<id>}` portable roots (#687 P5; spec agent §7.3 "Portable
// remembered paths"). A linked folder (`media.folder.map`) or a library (`library.add {id}`) is one
// id every server maps to a folder of its own, so a remembered rule naming a file under it holds
// on each server that maps the id: `tool:<Tool>(${folder:<id>}/<relative>)`.
//
// - **The registry** (`RootRegistry`): the server's registered linked folders (never a pending
//   one a probe chose) and its libraries, as `MappedRoot`s, folders oldest first.
// - **Naming** (`portable-names.ts` `portableNameIn`): the session's own workspace wins, a file
//   under the project keeps its `${project}` name or none (a folder mapped inside the project
//   never changes a P1 name), the sessions folder names nothing; otherwise the deepest registered
//   root holding the target by its registered path names it, ties going to a library, then the
//   older folder (as `media/roots.ts` `chooseRoot`). Candidates are the registered folders and the
//   online libraries that may hold the target (`mayHold`), resolved with the decision's other
//   folders (`resolveFolders`). The chosen root names nothing when it does not resolve, its real
//   path is not its registered one (no shallower root stands in), or it holds a `*`; every segment
//   check of `portablePath` stays.
// - **Bindings**: a record of a root allow (an own remember's or an adopted one) keeps
//   `rootBinding`, sha256 of `kind \0 id \0 root \0 rootKey` (and `\0 <volume key>` for a library):
//   a digest, no path (agent migration 0020). The mapping changed when the id's row here has another
//   root or root key, another accepted volume, or is gone; such a record lifts nothing (listed `changed`)
//   until the mapping is put back or the next trust adopts the line again. Denies are never bound.
// - **Denies** follow the mapping now: an id not mapped here matches nothing (listed `unmapped`); a
//   mapped one is bound to its registered root (`bindPortable`) and expanded at its real path
//   (`path-rule-folders.ts`), at the registered path when it fails to resolve (an unplugged NAS),
//   held late when it does not answer in time or when its real path holds a `*` (#770, as #763 O3).
import { createHash } from "node:crypto";
import { portableRootIdOf, portableRootOf, type Rule } from "@finisher/contracts";
import { mayHold } from "../media/roots.ts";

/** A root kind a portable rule can name besides the project and the workspace. */
export type RootKind = "folder" | "library";

/** A root this server maps (module docs). */
export interface MappedRoot {
  readonly kind: RootKind;
  readonly id: string;
  /** Registered: canonical and absolute when it was mapped. */
  readonly root: string;
  readonly rootKey: string;
  /** A library's accepted volume (its key). */
  readonly volume?: string;
  /** Whether it names files (a library only while online). */
  readonly names: boolean;
}

/** The server's mapped roots, folders oldest first (module docs). */
export interface RootRegistry {
  roots(): readonly MappedRoot[];
}

/** A registered linked folder as a mapped root. */
export const folderRoot = (f: { readonly id: string; readonly root: string; readonly rootKey: string }): MappedRoot => ({ kind: "folder", id: f.id, root: f.root, rootKey: f.rootKey, names: true });

/** A library as a mapped root: named by only while online; its volume by its key. */
export const libraryRoot = (l: { readonly id: string; readonly root: string; readonly rootKey: string; readonly volume: { readonly key: string }; readonly state: string }): MappedRoot => ({
  kind: "library",
  id: l.id,
  root: l.root,
  rootKey: l.rootKey,
  volume: l.volume.key,
  names: l.state === "online",
});

/** The server's roots: its registered linked folders (oldest first) and its libraries. */
export function serverRoots(folders: () => readonly { readonly id: string; readonly root: string; readonly rootKey: string }[], libraries: () => readonly Parameters<typeof libraryRoot>[0][]): RootRegistry {
  return { roots: () => [...libraries().map(libraryRoot), ...folders().map(folderRoot)] };
}

/**
 * A root's binding (module docs): a digest of its mapping, never a path. It hashes the root as
 * registered as well as its key: a key is normalised (NFC, case-folded on a case-insensitive
 * volume), so two different folders can share one (P5 review), and a remap between them must void
 * what was remembered under the other.
 */
export const rootBinding = (r: MappedRoot): string =>
  createHash("sha256").update([r.kind, r.id, r.root, r.rootKey, ...(r.kind === "library" ? [r.volume ?? ""] : [])].join("\0")).digest("hex");

/** Whether `command` is portable-shaped and names a folder or a library. */
export const isRootCommand = (command: string): boolean => portableRootIdOf(command) !== undefined;

/** The root a folder or library command names, when this server maps it. */
export function rootOf(roots: readonly MappedRoot[], command: string): MappedRoot | undefined {
  const id = portableRootIdOf(command);
  if (id === undefined) return undefined;
  const kind = portableRootOf(command);
  return roots.find((r) => r.kind === kind && r.id === id);
}

/** The binding of the root `command` names now; undefined when it names none or it is not mapped here. */
export function bindingFor(roots: readonly MappedRoot[], command: string): string | undefined {
  const r = rootOf(roots, command);
  return r === undefined ? undefined : rootBinding(r);
}

/** Why a root line applies to nothing here (contracts `ListedRule.rootState`): its root is not mapped, or (an allow's record) its mapping changed. */
export function rootStateOf(roots: readonly MappedRoot[], rule: Rule, recorded: string | null | undefined): "unmapped" | "changed" | undefined {
  if (!isRootCommand(rule.command)) return undefined;
  const now = bindingFor(roots, rule.command);
  if (now === undefined) return "unmapped";
  return rule.effect === "allow" && recorded !== undefined && recorded !== now ? "changed" : undefined;
}

/** A naming candidate with its real path now (`resolveFolders`: null failed, undefined no answer). */
export interface NamingRoot {
  readonly kind: RootKind;
  readonly id: string;
  readonly root: string;
  readonly real: string | null | undefined;
}

/** The roots that may name `target` (module docs): those that name files and may hold it, in registry order. */
export const namingCandidates = (roots: readonly MappedRoot[], target: string, platform: NodeJS.Platform): MappedRoot[] =>
  roots.filter((r) => r.names && mayHold(r.root, target, platform === "win32"));

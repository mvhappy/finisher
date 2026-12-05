// The folders a plugin's text redaction and the server log scrub take out whole (#545, #697).
//
// - **Server-wide** (`serverDirs`, given to `addLogRootSource`): the folders of the projects open
//   here and of those closed here this run (`openDirs`), the libraries and the linked folders
//   (pending ones too: `media.rootDirs`). Read again only after `onChange` tells of a change (the
//   project registry's `onRootsChanged`: a project opened or closed, a library mapped or removed,
//   a folder linked; and the media wiring's `onPendingFolders`: a folder pending in the probe
//   ledger came or went, #761: `rootsSignal`), at the next scrub or `hostRoots()`; a scrub of
//   many strings reads nothing, and the scrub recompiles only when what they name changed.
// - **Per project** (`rootsOf`): `hostRoots()` and the event's or job's project folder
//   (`dirOf`), so a hook payload's text and a pinned snapshot lose that folder even when no
//   open project names it. Cached per project and kept while `hostRoots()` is the same array
//   and the folder the same: `forHandler`'s memo compares roots by identity.
import type { RootDirs } from "../../media/roots.ts";
import { bothForms, hostRoots } from "./log.ts";

/** Where the plugin host learns the server's roots (`server.ts`: the project registry and the media wiring). */
export interface PluginRootSource {
  /** A project's folder; `undefined` while it is not known (`ProjectRegistry.dirOf`). */
  readonly dirOf: (projectId: string) => string | undefined;
  /** The folders every plugin text and log line loses now (`serverRootDirs`). */
  readonly serverDirs: () => ReadonlyArray<string>;
  /** Calls its listener when `serverDirs` may name other folders; answers the unsubscribe (`rootsSignal`). */
  readonly onChange: (changed: () => void) => () => void;
}

/** A change signal: `bump` calls every listener `subscribe` added (the registry's `onRootsChanged` to the plugin host). */
export function rootsSignal(): { readonly bump: () => void; readonly subscribe: (changed: () => void) => () => void } {
  const listeners = new Set<() => void>();
  return {
    bump: () => {
      for (const f of listeners) f();
    },
    subscribe: (f) => {
      const mine = () => f();
      listeners.add(mine);
      return () => void listeners.delete(mine);
    },
  };
}

/** The server's roots now: the open projects' folders, the libraries and the linked folders. */
export function serverRootDirs(openDirs: () => ReadonlyArray<string>, rootDirs: () => RootDirs): () => ReadonlyArray<string> {
  return () => {
    const r = rootDirs();
    return [...openDirs(), ...Object.values(r.libraries), ...Object.values(r.folders)];
  };
}

/** Projects whose roots are kept at once; the oldest is forgotten past it (and rebuilt on demand). */
const MAX_PROJECTS = 256;

/**
 * The known roots of a plugin text about `projectId` (none: the server's): `hostRoots()` and
 * the project's folder, the same array while neither changes.
 */
export function makeProjectRoots(dirOf?: (projectId: string) => string | undefined): (projectId: string | undefined) => readonly string[] {
  const kept = new Map<string, { readonly base: readonly string[]; readonly dir: string; readonly roots: readonly string[] }>();
  return (projectId) => {
    const base = hostRoots();
    const dir = projectId === undefined ? undefined : dirOf?.(projectId);
    if (projectId === undefined || dir === undefined) return base;
    const k = kept.get(projectId);
    if (k !== undefined && k.base === base && k.dir === dir) return k.roots;
    const more = bothForms(dir).filter((d) => !base.includes(d));
    const roots = more.length === 0 ? base : [...base, ...more];
    kept.delete(projectId);
    if (kept.size >= MAX_PROJECTS) kept.delete(kept.keys().next().value as string);
    kept.set(projectId, { base, dir, roots });
    return roots;
  };
}

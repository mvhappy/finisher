// The project registry's hooks as `serve` (`server.ts`) hands them over, kept apart so that
// `server.ts` stays within its size limit. The registry is built before the services some of its
// hooks call (the library service, the job engine, the reviews, remote ingest): each of those is
// bound once it runs (`late`), and a project opened before that is not told to it.
import { type MediaCacheService, releaseAll } from "./media/cache.ts";
import type { MediaWiring } from "./media/wiring.ts";
import type { PosterWiring } from "./project-poster-wiring.ts";
import type { RegistryOptions } from "./projects.ts";

/** The hooks bound after the registry is built. */
export interface LateHooks {
  /** An open project holds the libraries its assets live in (5D); one opened before the library service runs holds none. */
  libraryHold?: (ids: ReadonlyArray<string>) => { release(): void };
  /** Re-derived reviews (5E Decision 22), bound with the reviews. */
  onOpened?: (projectId: string) => void;
  /** Remote ingest's waiting finishes (Task 7), bound with its wiring. */
  ingestOpened?: (projectId: string) => void;
  /** Bound with the engine (`retireClosedLooks`). */
  retireWarm?: (projectId: string) => void;
}

export interface RegistryHookParts {
  readonly media: Pick<MediaWiring, "onOpened" | "onRebuilt" | "onCommitted" | "commitGate" | "reservedTxId" | "rootDirs">;
  /** `project.list`'s posters and durations (#1148): told of each open and each record. */
  readonly posters: Pick<PosterWiring, "opened" | "committed">;
  readonly mediaCache: Pick<MediaCacheService, "holdProject">;
  /** The plugin host's server roots are read again after it (#697). */
  readonly onRootsChanged: () => void;
}

type Hooked = "libraryUse" | "onOpened" | "onRebuilt" | "onCommitted" | "commitGate" | "reservedTxId" | "rootDirs" | "onRootsChanged";

export interface RegistryHooks {
  readonly late: LateHooks;
  readonly options: Required<Pick<RegistryOptions, Hooked>>;
}

export function registryHooks({ media, posters, mediaCache, onRootsChanged }: RegistryHookParts): RegistryHooks {
  const late: LateHooks = {};
  return {
    late,
    options: {
      libraryUse: (ids, projectId) =>
        releaseAll([late.libraryHold?.(ids), mediaCache.holdProject(projectId), { release: () => late.retireWarm?.(projectId) }]),
      onOpened: (id) => (late.onOpened?.(id), media.onOpened(id), posters.opened(id), late.ingestOpened?.(id)),
      onRebuilt: media.onRebuilt,
      onCommitted: (id, committed) => (media.onCommitted(id, committed), posters.committed(id, committed)),
      commitGate: media.commitGate,
      reservedTxId: media.reservedTxId,
      rootDirs: media.rootDirs,
      onRootsChanged,
    },
  };
}

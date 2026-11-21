/**
 * `asset.probe` of the catalogued library file at `rel` (the raw chain, `{ components }` of
 * base64 names) below `root`, opened once through the safe opener (`open_for_read`) with the
 * row's `expect` (`{ size, mtimeNs, fileId?, dev? }`) and the library's `hydrate`. Resolves to
 * the `Probe` JSON; rejects `FILE_CLOUD_ONLY`, `FILE_CHANGED`, `FILE_NOT_FOUND`,
 * `PATH_NOT_ALLOWED` (a link, a path leaving the root) or the probe's own error. `display`
 * names the file in errors only; it is never opened. `stage` as `probe`'s (an accepted SVG's
 * bytes for `media.svgCheck`, 6D Decision 13).
 */
export declare function libraryProbeFile(
  root: string,
  rel: { readonly components: ReadonlyArray<string> },
  expect: { readonly size: number; readonly mtimeNs: string; readonly fileId?: string; readonly dev?: string },
  hydrate: boolean,
  display: string,
  stage?: string,
): Promise<string>;

/**
 * Resolves a library root for `library.add` (plan 5D Decision 3), on a thread of its own:
 * resolves to `{ root, rootKey, identity, storage }` JSON: the canonical absolute path (links
 * resolved), its lookup key (NFC, `/` separators, lower-cased on a case-insensitive volume),
 * the `VolumeIdentity` (`@finisher/core-types`) and the detected storage kind (`local`,
 * `network`, `sync:<provider>`). Rejects `LIBRARY_ROOT_INVALID` (`details.reason`: `relative`,
 * `notFound`, `notDirectory`, `notUtf8`, `serverData`: the root holds or lies inside
 * `serverData`) or `LIBRARY_ROOT_UNREADABLE` (`details.code`; `TIMEOUT` past `timeoutMs`,
 * default 60 s). Opens no file under the root.
 */
export declare function libraryCanonicalRoot(path: string, serverData: string, timeoutMs?: number): Promise<string>;

/**
 * A library root's state now against its stored `VolumeIdentity` JSON: resolves to the
 * `RootState` JSON of `@finisher/core-types`. Never runs on the libuv pool or the JS thread.
 * One stat per root is in flight (`fin_library::root_state` is single-flight): a call while one
 * is pending waits on it. Past `timeoutMs` (default 60 s) it resolves `{ state: "timeout" }`
 * and the stat thread is left to finish (that root counts in `libraryProbeStatus().stuckProbes`
 * until a later probe of it answers anything else).
 */
export declare function libraryProbeRoot(root: string, identityJson: string, timeoutMs?: number): Promise<string>;

/** What the root probes are doing: `stuckProbes` roots whose latest probe timed out. */
export declare function libraryProbeStatus(): { stuckProbes: number };

/** `fin_probe::PROBE_VERSION`: the probe version the catalog stores per file (a file probed at an older one is probed again). */
export declare function libraryProbeVersion(): number;

/** A running watch of one library root (`libraryWatchStart`). */
export interface LibraryWatch {
  /** Stops the watch (idempotent): no message is delivered after it returns. */
  close(): void;
}

/**
 * Linux only (other systems throw `WATCH_UNSUPPORTED`): watches a local library root with one
 * inotify watch per directory, on the root's mount only (nested mounts and automount points
 * are not descended into, nothing is triggered), never a dot-directory, at most `maxWatches`
 * directories, on a thread of its own. `callback` gets JSON strings on the calling thread:
 * `{ ready: number }` after the first walk, `{ dirs: RawRel[] }` (directories whose entries
 * changed), `{ all: true }` (events were lost: poll everything), `{ failed: code }` (the watch
 * stopped: `WATCH_LIMIT`, `ENOSPC`, `EACCES`, `WATCH_ROOT_GONE`, …). Opens no file.
 */
export declare function libraryWatchStart(root: string, maxWatches: number, callback: (json: string) => void): LibraryWatch;

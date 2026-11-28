// Types of `media-cache.js` (re-exported by `index.d.ts`): the server's media cache (6B-1 plan
// Task 13; sub-project 6 spec §7.2).
import type { CacheGcResult, CacheStatus, EntryMeta } from "@finisher/core-types";

export type { CacheGcResult, CacheStatus, EntryMeta };

/** The most bytes one `readFile` returns. */
export declare const MEDIA_READ_MAX: number;

/** What the adoption at open did. */
export interface MediaCacheOpenReport {
  /** Directories without a row whose `meta.json` validated, key recomputed and files matched. */
  readonly adopted: number;
  /** Directories (and other names under a shard) that did not, deleted. */
  readonly deleted: number;
  /** Rows whose directory was gone. */
  readonly dropped: number;
  /** The index did not open (another schema version, damaged) and was made anew. */
  readonly indexReplaced: boolean;
  /** What could not be done and was left (a leftover under `.staging/` or `.trash/` that would not go). */
  readonly warnings: string[];
}

/**
 * `<server-data>/cache/media/`: entries are directories `<key[0..2]>/<key>/` (the payload and
 * `meta.json`), indexed in `index.db` (SQLite, WAL) by fin-node only; workers never touch it.
 * Every call runs in order on the cache's own thread. Errors: `CACHE_IO {reason: full |
 * io | index, freeBytes?, neededBytes?}` (a full volume fails the job without a retry),
 * `PLAN_MISMATCH {reason: cacheKey | cacheEntry, file?}` (an output that is not the entry it
 * claims), `SHM_REFUSED` (fin-shm's checks), `INVALID_OP {field}` (a malformed holder,
 * project id or byte count).
 */
export declare class MediaCache {
  private constructor();
  /**
   * Opens (creating) the cache with a cap of `capBytes` (absent: `min(50 GiB, 15 % of the
   * volume)`). Pins never outlive a server run: the server pins again what it opens. A row
   * without its directory is dropped; a directory without a row is adopted only when its
   * `meta.json` validates, its key recomputes and its files' hashes match, else deleted.
   */
  static open(serverData: string, capBytes?: number): Promise<MediaCache>;
  openReport(): MediaCacheOpenReport;
  /**
   * Closes the cache once every call before it is done: the index is let go (Windows cannot
   * delete an open SQLite file) and every call after it rejects with `CACHE_IO {reason: io}`
   * (but `openReport` and `entryDir`, which read no index).
   * Closing again does nothing.
   */
  close(): Promise<void>;
  /** Where the entry `key` lives (whether or not it exists); `null` for a malformed key. */
  entryDir(key: string): string | null;
  /** The cache's root: entry `k` is `<root>/<k[0..2]>/<k>` (#327: what the materialiser binds a `cache:<key>` input under). */
  readonly root: string;
  /**
   * The entry, its last use set to now; `null` when there is none or its directory is gone.
   * A hit records nothing else: a consumer (6B-1 Tasks 14–17) then calls `serve(key, projects)`
   * so the entry serves (reach) and is pinned for its projects, and `pin(key, "job:<id>")`
   * before it reads the entry's files (an unpinned entry may be evicted at any time).
   */
  lookup(key: string): Promise<EntryMeta | null>;
  /**
   * Records that `key` serves `projects`, as a commit does, and pins it for those open here;
   * false when there is no such entry. Adopted entries serve no project until this or a commit.
   */
  serve(key: string, projects: ReadonlyArray<string>): Promise<boolean>;
  /**
   * Moves `<jobOutDir>/<key>/` into the cache (after the worker exited): fin-shm's checks,
   * `meta.json` and every file's size and BLAKE3 verified, renamed into place, then indexed
   * with the `projects` it serves (pinned for those open). An entry already there wins: its
   * meta is answered and the projects are added. Evicts down to the cap afterwards.
   */
  commit(jobOutDir: string, key: string, projects: ReadonlyArray<string>): Promise<EntryMeta>;
  /** Pins `key` for `holder` (`job:<id>`, `project:<id>`, `http:<id>`, `refresh:<branch>:<txId>`); false when there is no such entry. */
  pin(key: string, holder: string): Promise<boolean>;
  unpin(key: string, holder: string): Promise<boolean>;
  /**
   * Removes the entry `key` now, unless a `job:` or `http:` pin holds it (a project's does not):
   * a preview frame drawn with a retryable skip, asked for again. `absent`: no such entry.
   */
  discard(key: string): Promise<"removed" | "absent" | "held">;
  /**
   * Pins every entry made from the content `fingerprint` for `holder` (`refresh:<branch>:<txId>`: an
   * automatic refresh's old content while it can be undone, 6E Task 29); how many it newly pinned.
   */
  pinFingerprint(fingerprint: string, holder: string): Promise<number>;
  /** Removes every pin of `holder` (a job's end hook); how many. */
  release(holder: string): Promise<number>;
  /** The project is open here: every entry serving it is pinned until `unpinProject`. */
  pinProject(projectId: string): Promise<number>;
  unpinProject(projectId: string): Promise<number>;
  pinsOf(key: string): Promise<string[]>;
  /**
   * Up to `len` bytes (at most {@link MEDIA_READ_MAX}) of the entry file `file` from `offset`,
   * opened through fin-shm's checked opener (no link at any segment, one hard link, at most the
   * listed size): empty at or past the end, `null` when there is no such entry or the entry
   * lists no such file (`meta.json` is not listed). A link or a file larger than listed is
   * `SHM_REFUSED`. A shorter answer than asked, inside the file, means the file is shorter than
   * listed. Serving a file (spec §7.3) is a series of these reads, the entry pinned `http:<id>`.
   */
  readFile(key: string, file: string, offset: number, len: number): Promise<Buffer | null>;
  /**
   * Lists, in the job's `in/manifest.json` (`inDir`, written by `prepareMediaJob`), the `1080`
   * proxy of each asset's fingerprint the index holds (`ManifestAsset.proxies`: tier, key, its
   * input `cache:<key>`, codec; each input added to `in/inputs.json`), pinned for `holder`
   * (`job:<id>`; release it when the job ends). Each listed entry is a hit: it now serves
   * `projects` (the job's, as `serve`), so they reach it and pin it while open. Resolves to the
   * inputs added (the materialiser binds them under `root`): none when no asset has a proxy,
   * and then the manifest is left as it is.
   */
  attachProxies(inDir: string, holder: string, projects: ReadonlyArray<string>): Promise<string[]>;
  /**
   * 6C Task 21: fills the `pcm` of the job's `in/manifest.json` (by asset id: `{key, input}`) with
   * the current `pcm48` entry of each asset's fingerprint (its input added to `in/inputs.json`),
   * pinned for `holder` (`job:<id>`; release it when the job ends) and serving `projects`.
   * Resolves to the inputs added: none when no asset has one.
   */
  attachPcm(inDir: string, holder: string, projects: ReadonlyArray<string>): Promise<string[]>;
  /**
   * The `1080` proxy entry of the content `fingerprint` that `attachProxies` would list (the newest
   * current one), now serving `projects` (pinned for those open), or `null` when there is none.
   * Pins nothing for a job: `media.thumbs` plans from its `meta.json` (the original's media
   * information and decoder class) when the original is not read.
   */
  currentProxy(fingerprint: string, projects: ReadonlyArray<string>): Promise<EntryMeta | null>;
  /** The entries made from the source with this fingerprint. */
  entriesFor(asset: { readonly fingerprint: string }): Promise<EntryMeta[]>;
  /** The projects `key` serves (reach for media bytes, spec §7.3). */
  projectsOf(key: string): Promise<string[]>;
  status(): Promise<CacheStatus>;
  /** Evicts unpinned entries, least recently used first, down to `targetBytes` (at most the cap). */
  gc(targetBytes?: number): Promise<CacheGcResult>;
  /** Sets the cap (absent: the default) and evicts down to it. */
  setCap(capBytes?: number): Promise<CacheGcResult>;
  /** @internal Test builds only: a commit stops after its rename; the pre-move free-space check reads `freeBytes`. */
  setFaultsForTest(faults: { readonly stopAfterRename?: boolean; readonly freeBytes?: number | null }): Promise<void>;
}

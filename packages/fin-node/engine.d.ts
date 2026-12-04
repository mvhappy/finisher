// Types of `engine.js`: one project's op log (crates/fin-node/src/engine.rs and the modules it calls).
import type { EngineMediaJobs } from "./media-jobs.js";

/**
 * @internal Where a test tick stops or panics in its folder I/O: an import's read, an export's
 * write, or the automatic compaction step's `compaction/` listing, fresh read, pack write,
 * snapshot write (phase 1 and the seed supersede) or delete.
 */
export type TickPoint =
  | "import"
  | "export"
  | "compactList"
  | "compactRead"
  | "compactWrite"
  | "compactSnapshotWrite"
  | "compactDelete";

/** The JSON `Engine.patchesPageAt` resolves to. */
export interface PatchesPage {
  generation: { incarnation: string; n: number };
  patches: import("@finisher/core-types").PatchRecord[];
}

/** `Engine`'s media job calls, declared in `media-jobs.d.ts` (merged into the class). */
export interface Engine extends EngineMediaJobs {}

/** A session's binding of a branch (`Engine.bind`). */
export interface Binding {
  /** Ends the binding; a second call does nothing. Harmless after the engine closed. */
  release(): void;
}

/**
 * One project's op log. Short calls run on the libuv thread pool; long calls (`create`,
 * `open`, `takeover`, `verify`, `rebuild`, `compact`, `close`) run one at a time, in call
 * order, on the engine's own worker thread. Automatic maintenance never holds the store that
 * way: once the engine has been quiet for 30 s, the daily backup runs off the store (calls go
 * on; a long call cancels it) and compaction one short step at a time. While a
 * long call runs, a short call rejects with `ENGINE_BUSY` at once, parking no pool thread
 * (`details: { operation, sinceMs }`, transient: the caller retries); `status()` answers at once from a cached
 * status with `busy` set. Every method rejects with a
 * `FinNodeError`. JSON payloads follow the fin-core schema (`@finisher/core-types`) and the
 * fin-store `ProjectStatus` / report shapes (camelCase).
 *
 * A maintenance thread ticks the store every 500 ms (following the folder, exporting, driving
 * the lease; scheduling backups and compaction) until `close`. An engine garbage-collected
 * without `close` is closed (and flushed) on its worker thread.
 */
export declare class Engine {
  private constructor();
  /**
   * Creates a project; `rate` is a rational string such as `"30"` or `"30000/1001"`.
   * `idemKey`: a retry with the same key returns the project this create made (opened again)
   * instead of `PROJECT_EXISTS`; with another name or rate it is `IDEM_KEY_REUSED`. An empty or
   * whitespace-only name is `INVALID_NAME`.
   */
  static create(serverData: string, projectDir: string, name: string, rate: string, options?: { idemKey?: string | undefined }): Promise<Engine>;
  /**
   * Opens a project: acquires the lease or follows, imports, rebuilds a missing or damaged DB.
   * `relocate`: the project now lives in `projectDir` although the folder it was recorded at
   * cannot be reached (otherwise `PROJECT_ORIGINAL_UNREACHABLE`). Never set it automatically.
   */
  /** `expectId`: the project the folder must hold, checked before the lease (`PROJECT_NOT_FOUND {reason: changed}`). */
  static open(serverData: string, projectDir: string, options?: { relocate?: boolean; expectId?: string }): Promise<Engine>;
  readonly projectId: string;
  /** Head revision of `branch` (0 when it does not exist). */
  head(branch: string): Promise<number>;
  /**
   * Commits a `Tx` (JSON); resolves to the `CommittedTx` JSON. With `generationJson`
   * (`{"incarnation": string, "n": number}`, from `opsSinceAt` or `status`), rejects with
   * `HISTORY_REWOUND` when the branch was rewound or the database rebuilt since.
   * `metaJson` (`{actor?: {kind, session?, call?}, guard?: WriteGuard}`): `actor` (finisherd's
   * `callMeta`) is the actor of the `log.commit` diagnostics entry; `guard` (branch ids:
   * `{denyBranches?, allowBranches?}`) is checked by the store inside the write transaction
   * against the branch the call changes (`BRANCH_PROTECTED`, `BRANCH_NOT_ALLOWED`). A
   * `metaJson` or `guard` that does not decode is `INVALID_OP`. Every writing branch and
   * history call (and `recover`) takes it too. With `generations: true` in it (NODE-6) the
   * answer is `{ result, generations: { [branchId]: { incarnation, n } } }`: the usual JSON as
   * `result`, and the generation of each branch it holds records on, read with the write.
   */
  commit(txJson: string, generationJson?: string, metaJson?: string): Promise<string>;
  /**
   * The plan of `commit` (`tx.commit {dryRun: true}`, spec 4 §4.9.7 question 10): the same
   * arguments and answer (with `generations: true`, the same `{ result, generations }`), the
   * `CommittedTx` the commit would make, under the namespace the device's claim would take;
   * nothing kept, claimed or published, no read-only or lease check, the write guard still
   * applied. Its `log.commit` entry's outcome is `dryRun`. A txId already committed answers
   * that commit with `deduped: true` (`CommitAnswer`, #617).
   */
  planCommit(txJson: string, generationJson?: string, metaJson?: string): Promise<string>;
  /** Resolves to `{ rev, project, generation: { incarnation, n } }` JSON, read together. */
  snapshot(branch: string): Promise<string>;
  /**
   * As `snapshot`, for the project after `rev` (rebuilt in memory, nothing written); its
   * `generation` is the branch's now. `REV_UNAVAILABLE {reason: afterHead | folded}` for a rev
   * past the head or one the store can no longer rebuild.
   */
  snapshotAt(branch: string, rev: number): Promise<string>;
  /** Resolves to the `CommittedTx[]` JSON with `rev > rev`. */
  opsSince(branch: string, rev: number): Promise<string>;
  /**
   * Resolves to `{ generation: { incarnation, n }, ops: CommittedTx[] }` JSON, read together.
   * `limit`: at most that many records, revs `rev + 1 ..= rev + limit` (a page; NODE-2).
   */
  opsSinceAt(branch: string, rev: number, limit?: number): Promise<string>;
  /**
   * Resolves to {@link PatchesPage} JSON, read together (#320): the records on `branch` with
   * `rev > after`, each as the patch between the states either side of it. At most `limit`
   * records (default 256) and `maxBytes` of JSON (default 1 MiB; always one record when there
   * is one); a record whose patch is over 4 MiB is `{ rev, txId, author, branch, kind?, resync:
   * true }` (read `snapshot` instead). Rejects with `REV_UNAVAILABLE { reason: "folded" }` when
   * the state after `after` can no longer be rebuilt.
   */
  patchesPageAt(branch: string, after: number, limit?: number, maxBytes?: number): Promise<string>;
  /**
   * Resolves to the `ProjectStatus` JSON (`fin project status`) plus `busy`: `null`, or
   * `{ operation, sinceMs }` while a long call runs (the status is then the one cached after the
   * last tick or long call).
   */
  status(): Promise<string>;
  /**
   * `{ status, seq }` JSON: `status()`'s answer and the number of the last event (`onEvent`'s
   * `seq`) emitted before it was read. Events numbered up to `seq` are older than it (their
   * changes are in it), later ones never older: a subscriber starting from it drops the former.
   */
  statusAt(): Promise<string>;
  /**
   * What became of `txId`: the `CommittedTx` JSON; or, when it was set aside,
   * `{ "setAside": { txId, branch, reason, origin } }` JSON (`reason`: `SUPERSEDED`,
   * `DIVERGED_TAIL`, `SALVAGED`, `MISSING_FROM_FOLDER`, `STALE_EPOCH`, `MALFORMED`,
   * `CONFLICT_COPY`; `origin`: `local`, `folder`, `foreign`, `salvage`); or `null` when unknown.
   */
  txGet(txId: string): Promise<string | null>;
  /**
   * The `HistoryLog` JSON of `branch`: its head and its last `limit` records below rev `before`
   * (absent: through the head), oldest first (`history.log`, review batch L).
   */
  log(branch: string, before: number | undefined | null, limit: number): Promise<string>;
  /**
   * As `log`, with only the records whose stored record or diff names `asset` (its id as a JSON
   * string): an asset's refreshes and what undoes or reverts them, without the rest of the log
   * (6E Task 29). Each lineage branch is checked contiguous (`DB_ERROR` for a gap).
   */
  logOfAsset(branch: string, asset: string, before: number | undefined | null, limit: number): Promise<string>;
  /**
   * Stops status reporting the rewind of `branch` that started `generation`; `false` if none.
   * `metaJson`'s guard names the caller's credential, refused once ended (`CREDENTIAL_REVOKED`).
   */
  acknowledgeRewind(branch: string, generation: number, metaJson?: string): Promise<boolean>;
  /** Acknowledges the incomplete salvage of kept copy `copy`; `false` if none is listed. `metaJson` as above. */
  acknowledgeSalvage(copy: string, metaJson?: string): Promise<boolean>;
  /** Makes a branch: `BranchCreate` JSON (camelCase); resolves to the `BranchCreated` JSON. */
  branchCreate(reqJson: string, metaJson?: string): Promise<string>;
  /** Resolves to the `BranchView[]` JSON (`main` first; with `all`, archived ones too). */
  branches(all: boolean): Promise<string>;
  /** Renames, archives or restores a branch: `BranchSet` JSON; resolves to the `CommittedTx` JSON. */
  branchSet(reqJson: string, metaJson?: string): Promise<string>;
  /** Resolves to the JSON string of the id a branch reference (id, name, `<name>#<id>`) names. */
  resolveBranch(name: string): Promise<string>;
  /**
   * What a merge of `from` into `into` would do at their heads now: `{from, into}` JSON (branch
   * references); resolves to the `ReviewPlan` JSON (one entry per source record, oldest first,
   * at most 10,000: `truncated`). A read: writes nothing, works on a follower (plan 5E Decision 7).
   */
  reviewPlan(reqJson: string): Promise<string>;
  /**
   * `branch.seen`'s summary (arch D41, #303): the records of authors other than `reader` on
   * `branch` with `from < rev <= upTo`, oldest first, at most 20 (each with at most 16 entity
   * ids and their total), the rest counted in `more`; `through` is `upTo` (at most the head) when
   * none is left out, else the last listed rev. Resolves to `{head, generation, through, others,
   * more}` JSON, read together. A read: works on a follower.
   */
  branchSeen(branch: string, from: number, upTo: number, reader: string): Promise<string>;
  /** `HistoryReq` JSON (`to`: undo back to a checkpoint); resolves to the `HistoryResult` JSON. */
  undo(reqJson: string, metaJson?: string): Promise<string>;
  /** `HistoryReq` JSON; resolves to the `HistoryResult` JSON. */
  redo(reqJson: string, metaJson?: string): Promise<string>;
  /** `CheckpointReq` JSON; resolves to the `CommittedTx` JSON. */
  checkpoint(reqJson: string, metaJson?: string): Promise<string>;
  /** `MergeReq` JSON; resolves to the `MergeReport` JSON. */
  merge(reqJson: string, metaJson?: string): Promise<string>;
  /** `CherryPickReq` JSON; resolves to the `HistoryResult` JSON. */
  cherryPick(reqJson: string, metaJson?: string): Promise<string>;
  /** `RevertReq` JSON; resolves to the `HistoryResult` JSON. */
  revert(reqJson: string, metaJson?: string): Promise<string>;
  /** `DropReq` JSON (drop or undrop origins of a source branch for a target); resolves to the `CommittedTx` JSON. */
  drop(reqJson: string, metaJson?: string): Promise<string>;
  /** `DropManyReq` JSON (#375: a review's drops in one transaction, several `drop` records); resolves to the `DropManyReport` JSON. finisherd's review workflow only. */
  dropMany(reqJson: string, metaJson?: string): Promise<string>;
  /** Long call: lists recoverable groups and, with `create`, makes their branches (`RecoverReq` JSON); resolves to the `RecoverReport` JSON. */
  recover(reqJson: string, metaJson?: string): Promise<string>;
  /**
   * Long call: takes `branch`'s lease over (default `main`; an id, an active name or
   * `<name>#<id>`, `BRANCH_NOT_FOUND` for none); resolves to the `ProjectStatus` JSON.
   */
  takeover(confirm: boolean, branch?: string): Promise<string>;
  /** Long call: resolves to the `VerifyReport` JSON (`{ ok, checks: [{ name, ok, details }] }`). */
  verify(): Promise<string>;
  /**
   * Long call (#363): removes the project's `assets/matte-<blake3>.mp4` files at least `minAgeS`
   * seconds old (by the folder's own clock) that no record of the log names, keeping every file
   * on any doubt (on storage that is not local, every file this server did not place:
   * `placeMatte`); resolves to the `MatteSweepReport` JSON (`media-matte.d.ts`). `minAgeS` below
   * 60 (the matte hook's time budget) rejects `INVALID_REQUEST {field: "minAgeS", value, min}`.
   *
   * Precondition: finisherd runs it only under the matte hook's per-project turn. A replayed
   * hook that reuses an existing orphan through `placeContentOnce` leaves the file's times as
   * they were, so the age rule does not protect that file: only the turn keeps the sweep from
   * removing it between the placement and the hook's commit.
   */
  sweepMattes(minAgeS: number): Promise<string>;
  /**
   * The matte hook's placement (#363, owner decision 2026-11-26): moves the host's own finished,
   * synced file `from` into the project's `assets/` folder `assets` (absolute, on one volume) as
   * `matte-<BLAKE3 of its bytes>.mp4`, write-once as `placeContentOnce` does, after recording
   * the digest, durably, in this server's database of the project. On storage that is not local
   * `sweepMattes` considers only recorded files. Queued behind long calls, off the JS thread.
   * Resolves `{name, created}` JSON; rejects as `placeContentOnce` does, or with the record's
   * error, in which case nothing is placed.
   */
  placeMatte(from: string, assets: string): Promise<string>;
  /** Long call: rebuilds the database from the folder; resolves to the `RebuildReport` JSON. */
  rebuild(): Promise<string>;
  /**
   * Long call: compacts now (forced); resolves to `{ skipped, manifests, packsWritten, replaced,
   * finished, deleted, waiting: [name, why][], abandoned: [name, why][] }` JSON.
   */
  compact(): Promise<string>;
  /**
   * Delivers every later store event to `cb` (replacing an earlier callback); events from
   * before the first registration are buffered (the newest 1024). Does not keep the process
   * alive. A callback that throws is reported with `process.emitWarning` (code
   * `FIN_NODE_EVENT_CALLBACK`). Events (JSON):
   * - `{ type: "applied", tx: CommittedTx }`: a record imported from the folder (by a tick, at
   *   open, by a takeover or a rebuild);
   * - `{ type: "status", status: ProjectStatus }`: the status changed;
   * - `{ type: "rewound", branch, fromRev, quarantined, own, generation, incarnation }`;
   * - `{ type: "rebuilt", incarnation }`: the database was rebuilt; earlier revs may differ now;
   * - `{ type: "error", error: { code, message, details, fix? }, fatal: boolean }`: a tick or an
   *   automatic backup/compaction failed (`fatal`: it panicked and the engine is dead);
   * - `{ type: "lagged", dropped }`: first after registration when the buffer overflowed.
   *
   * `seq` numbers the events as they are emitted, from 1 (`lagged`: 0); see `statusAt`.
   */
  onEvent(cb: (json: string, seq: number) => void): void;
  /**
   * Resolves to the `FramePlan` JSON of `timeline` (`null`: the main timeline) on `branch` at
   * `at` (a rational time string). Captions are measured with the server's shared measurer;
   * a caption whose font bytes are missing is unmeasured (`layout: null`, `unmeasured`),
   * never an error, and the missing files are queued for fetching. `rev`: the branch rev the
   * caller resolved `timeline` at; a named timeline missing from a head at another rev (moved
   * on, or rewound) is `CONFLICT` (`details: { reason: "TIMELINE_GONE", timeline, rev, head }`), never
   * another timeline. Missing at `rev` (or with no `rev`): `NOT_FOUND`.
   */
  evalFrame(branch: string, timeline: string | null | undefined, at: string, rev?: number | null): Promise<string>;
  /**
   * Resolves to the `AudioPlan` JSON of `timeline` on `branch` over `[from, to)`. `rev` as
   * `evalFrame`'s.
   */
  evalAudio(branch: string, timeline: string | null | undefined, from: string, to: string, rev?: number | null): Promise<string>;
  /**
   * Resolves to the `FontsPlan` JSON (`{ ops, notes }`): the `font.pin` ops to prepend to a tx
   * of `opsJson` (a JSON `Op[]`) on `branch`. The ops are applied to a copy of the head first,
   * so a tx that cannot apply rejects here as at commit. The tx itself is never changed.
   * `schemaVersion` and `minSchemaVersion`: the tx's, when the client sends them (#720): ops of a
   * client one additive model step ahead whose floor this server meets are read as `commit` reads
   * its tx (strictly; `EDIT_TOO_NEW` for what only the newer model names).
   */
  fontsPlan(branch: string, opsJson: string, schemaVersion?: number | null, minSchemaVersion?: number | null): Promise<string>;
  /**
   * Sets the project's collection flag in `finisher.project.json` (needs the writer lease:
   * `PROJECT_READ_ONLY` otherwise) and in the server's journal; `never` purges the project's
   * diagnostics entries. Resolves to `{ project, collect }` JSON. `metaJson` as for
   * `acknowledgeRewind`.
   */
  setCollect(collect: "default" | "never", metaJson?: string): Promise<string>;
  /**
   * Binds a session to `branch` (an id, a name or `<name>#<id>`; U2 stage 3 Task 11): while the
   * `Binding` lives, the branch's lease, when this server holds it, is kept from its idle
   * release (spec 4 §4.9.3 "Bound sessions"). It acquires nothing: the branch's next write
   * does. Ended by `release()` or garbage collection. `BRANCH_NOT_FOUND`; `ENGINE_BUSY` during
   * a long call.
   */
  bind(branch: string): Promise<Binding>;
  /**
   * Stops maintenance, flushes the export and closes the database (after long calls queued
   * before it); later calls reject with `ENGINE_CLOSED`. Idempotent.
   */
  close(): Promise<void>;
  /** @internal Test builds only (`test-hooks`): rejects with `INTERNAL` and kills the engine. */
  panicForTest(): Promise<void>;
  /** @internal Test builds only: the next maintenance tick panics. */
  panicNextTickForTest(): void;
  /** @internal Test builds only: the next long call keeps the store `ms` longer. */
  delayNextLongCallForTest(ms: number): void;
  /** @internal Test builds only: the next long call keeps the store until `releaseLongCallForTest` (#986). */
  holdNextLongCallForTest(): void;
  /** @internal Test builds only: whether a long call is held now by `holdNextLongCallForTest`. */
  longCallHeldForTest(): boolean;
  /** @internal Test builds only: lets the held long call go on. */
  releaseLongCallForTest(): void;
  /** @internal Test builds only: automatic work starts once the engine has been quiet for `ms` (30 s otherwise). */
  setAutoIdleForTest(ms: number): void;
  /** @internal Test builds only: each automatic backup waits `ms` between its copy and its checks. */
  pauseAutoBackupForTest(ms: number): void;
  /** @internal Test builds only: whether an automatic backup is running. */
  autoBackupRunningForTest(): boolean;
  /** @internal Test builds only: each in-session seed rebuild waits `ms` once built, before its swap. */
  pauseAutoSeedRebuildForTest(ms: number): void;
  /** @internal Test builds only: whether an in-session seed rebuild is running. */
  autoSeedRebuildRunningForTest(): boolean;
  /** @internal Test builds only: what the last long call or close that stopped a running seed rebuild found it had done (`reported`: it told the store itself). */
  autoSeedRebuildStopForTest(): "none" | "cancelled" | "built" | "failed" | "reported";
  /** @internal Test builds only: the next in-session seed rebuild's reconnect after its swap fails (#762). */
  failNextSeedRebuildReconnectForTest(): void;
  /** @internal Test builds only: the next reap of a running automatic backup waits, holding its slot, until a long call has the store and the backup has finished. */
  holdNextBackupReapForTest(): void;
  /** @internal Test builds only: the automatic backups started, and the outcomes told to the store. */
  autoBackupCountsForTest(): [started: number, reported: number];
  /** @internal Test builds only: where a reap armed by `holdNextBackupReapForTest` is (`inOrder`: a long call took the store while the backup ran, and it finished meanwhile). */
  backupReapHoldForTest(): "off" | "armed" | "holding" | "inOrder" | "outOfOrder";
  /** @internal Test builds only: emits a synthetic `rewound` event. */
  emitRewoundForTest(branch: string, fromRev: number): void;
  /** @internal Test builds only: records a rewind of branch id `branch` from `fromRev` in the store (no event); the new generation's `n`. */
  recordRewindForTest(branch: string, fromRev: number): number;
  /** @internal Test builds only: whether the maintenance thread runs. */
  maintenanceRunningForTest(): boolean;
  /**
   * @internal Test builds only: the next tick stops in its folder I/O, outside the store mutex
   * (`import`: after the scan, before the apply; `export`: before a segment's write; a point
   * of the automatic compaction step, `TickPoint`), until `releaseTickForTest`.
   */
  hangNextTickForTest(point: TickPoint): void;
  /** @internal Test builds only: the next tick panics in its folder I/O, outside the store mutex. */
  panicNextTickIoForTest(point: TickPoint): void;
  /** @internal Test builds only: the grace period between compaction's phases is `ms`. */
  setCompactionGraceForTest(ms: number): void;
  /** @internal Test builds only: whether a tick is stopped at the armed point (never waits for the store mutex). */
  tickHungForTest(): boolean;
  /** @internal Test builds only: lets the stopped tick go on (never waits for the store mutex). */
  releaseTickForTest(): void;
  /**
   * @internal Test builds only: the next write's folder phase (U2 stage 3 Task 10) stops at
   * `step`, outside the store mutex, until `releaseWritePhaseForTest`.
   */
  holdNextWritePhaseForTest(step: "acquire" | "pass" | "fence"): void;
  /** @internal Test builds only: whether the held write phase has reached its step. */
  writePhaseHeldForTest(): boolean;
  /** @internal Test builds only: lets the held write phase go on. */
  releaseWritePhaseForTest(): void;
  /** @internal Test builds only: maintenance ticks run so far. */
  ticksForTest(): number;
  /** @internal Test builds only: lets go of branch `branch`'s lease now. */
  releaseLeaseForTest(branch: string): void;
  /** @internal Test builds only: the bindings alive on `branch` now. */
  bindingsForTest(branch: string): number;
  /**
   * @internal Test builds only: a status refresh computes the summary of the pins now and
   * pauses before publishing it while `txJson` is committed (rescanning the pins); the newer
   * summary must be the last one published.
   */
  fontPublishRaceForTest(txJson: string): void;
}

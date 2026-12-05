// The project registry's service shape and its options (`projects.ts` makes it): the calls the
// handlers, the chain and the media wiring make on open projects, and what `server.ts` wires in.
import type { AudioPlan, BranchView, CommitAnswer, CommittedTx, CompactReport, FontsPlan, FramePlan, ProjectStatusView, RebuildReport, VerifyReport } from "@finisher/core-types";
import type { FinError, Generation, HistoryLogResult, ProjectEvent, TxGetResult } from "@finisher/contracts";
import type { Engine } from "@finisher/fin-node";
import type { Effect, Stream } from "effect";
import type { CallMeta } from "./diagnostics.ts";
import type { CommitGate, CommitReach } from "./media/template-gate.ts";
import type { HistoryOp, HistoryPayload, HistoryResults } from "./history.ts";
import type { StreamSource } from "./op-stream.ts";
import type { MediaJobPrepared, OpenExpect, ProjectRef } from "./open-project.ts";
import type { RootDirs, Roots } from "./media/roots.ts";
import type { ProjectIndex } from "./project-index.ts";
import type { TrustedRoot } from "./project-root.ts";

export interface ProjectRegistryShape {
  /** `idemKey`: a retry with the same key returns the project that create made. */
  readonly create: (dir: string, name: string, rate: string, idemKey?: string) => Effect.Effect<ProjectRef, FinError>;
  /**
   * `expect.projectId`: the project the chain read in the folder: another one there now is
   * `PROJECT_NOT_FOUND {reason: changed}`, checked before it is registered. `attachOnly`: only
   * an engine open here already answers (the caller was not checked for loading one).
   */
  readonly open: (dir: string, relocate?: boolean, expect?: OpenExpect) => Effect.Effect<ProjectRef, FinError>;
  /**
   * `generation`: `HISTORY_REWOUND` if the branch moved. `reach`: who commits, for `commitGate` (none: the server).
   * `dryRun` (`tx.commit {dryRun: true}`): the engine's `planCommit` after the gate's read-only `dry` check, nothing published (a committed txId's: `deduped: true`, #617).
   */
  readonly commit: (projectId: string, tx: unknown, generation?: Generation, meta?: CallMeta, reach?: CommitReach, dryRun?: boolean) => Effect.Effect<CommitAnswer, FinError>;
  /** `branch`: an id, a name or `<name>#<id>`; resolved to the id first. */
  readonly snapshot: (
    projectId: string,
    branch: string,
  ) => Effect.Effect<{ rev: number; project: unknown; generation: Generation }, FinError>;
  /** As `snapshot`, for the project after `rev` (the engine's `snapshotAt`: `REV_UNAVAILABLE {reason: afterHead | folded}`). */
  readonly snapshotAt: (projectId: string, branch: string, rev: number) => Effect.Effect<{ rev: number; project: unknown; generation: Generation }, FinError>;
  /** Every branch (`all`: archived ones too). */
  readonly branches: (projectId: string, all: boolean) => Effect.Effect<{ branches: BranchView[] }, FinError>;
  /**
   * A branch or history write (`payload`: the RPC payload; the engine's request is the same
   * less `projectId`). Runs under the commit lock; afterwards every record of the result is
   * published to its own branch's hub, in rev order (nothing for a dry run).
   */
  readonly history: <O extends HistoryOp>(projectId: string, op: O, payload: HistoryPayload, meta?: CallMeta) => Effect.Effect<HistoryResults[O], FinError>;
  /**
   * `branch` is resolved to its id first (hubs are keyed by id). Replays `rev > fromRev`, then follows live commits and imports: every rev exactly once, in
   * order. Ends with `HISTORY_REWOUND` once history it reported (or started from) is rewound,
   * at once when `generation` (what the caller read `fromRev` at) is not the branch's now,
   * and with `ENGINE_CLOSED` when the engine is evicted (subscribe again to reopen it).
   * `source` (#320): what it carries, op records by default (`patch-stream.ts`: patches).
   */
  readonly subscribe: <T extends { readonly rev: number } = CommittedTx>(
    projectId: string,
    branch: string,
    fromRev: number,
    generation?: Generation,
    source?: StreamSource<T>,
  ) => Stream.Stream<T, FinError>;
  /**
   * `project.close`: ends its subscribers with `ENGINE_CLOSED {reason: closed}`, waits for the
   * commit lock and closes the engine (in-flight calls finish; the export is flushed and the
   * lease released). `false` when it was not open. The next call reopens it.
   */
  readonly close: (projectId: string) => Effect.Effect<{ closed: boolean }, FinError>;
  /** The status now, then every status change and rewind/rebuild/background error. */
  readonly events: (projectId: string) => Stream.Stream<ProjectEvent, FinError>;
  readonly status: (projectId: string) => Effect.Effect<ProjectStatusView, FinError>;
  /** Takes `branch`'s lease over (an id, an active name or `<name>#<id>`; `BRANCH_NOT_FOUND` for none). */
  readonly takeover: (projectId: string, confirm: boolean, branch: string) => Effect.Effect<ProjectStatusView, FinError>;
  /**
   * A session's binding of `branch` (U2 stage 3 Task 11): while any lives the project is not
   * idle-closed and, on each engine it opens on, the branch's lease is kept from its idle
   * release (`project-bindings.ts`). Acquires no lease.
   */
  readonly bind: (projectId: string, branch: string) => Effect.Effect<{ release(): void }, FinError>;
  readonly verify: (projectId: string) => Effect.Effect<VerifyReport, FinError>;
  readonly rebuild: (projectId: string) => Effect.Effect<RebuildReport, FinError>;
  readonly compact: (projectId: string) => Effect.Effect<CompactReport, FinError>;
  readonly txGet: (projectId: string, txId: string) => Effect.Effect<TxGetResult, FinError>;
  /** `history.log`: the head and the last `limit` records of `branch` below `before`, oldest first. */
  readonly historyLog: (projectId: string, branch: string, before: number | undefined, limit: number) => Effect.Effect<HistoryLogResult, FinError>;
  /** As `historyLog`, with only the records naming `asset` (fin-store's `log_of_asset`: an asset's refreshes and what undoes them, 6E Task 29). */
  readonly assetLog: (projectId: string, branch: string, asset: string, before: number | undefined, limit: number) => Effect.Effect<HistoryLogResult, FinError>;
  /** `meta`'s guard names the caller's credential: refused once it is revoked (review of 5A Tasks 8–9, L1). */
  readonly acknowledgeRewind: (projectId: string, branch: string, generation: number, meta?: CallMeta) => Effect.Effect<boolean, FinError>;
  readonly acknowledgeSalvage: (projectId: string, copy: string, meta?: CallMeta) => Effect.Effect<boolean, FinError>;
  /** `eval.frame`: `timeline` absent: the main timeline; one gone since `rev` is `CONFLICT` (`TIMELINE_GONE`). */
  readonly evalFrame: (projectId: string, branch: string, timeline: string | undefined, at: string, rev?: number) => Effect.Effect<FramePlan, FinError>;
  readonly evalAudio: (
    projectId: string,
    branch: string,
    timeline: string | undefined,
    from: string,
    to: string,
    rev?: number,
  ) => Effect.Effect<AudioPlan, FinError>;
  /** `fonts.plan`: the pins to prepend to a tx of `ops` on `branch` (nothing is committed). */
  /** `stamp`: the tx's `schemaVersion` and `minSchemaVersion` when the client sent them (#720). */
  readonly fontsPlan: (
    projectId: string,
    branch: string,
    ops: ReadonlyArray<unknown>,
    stamp?: { readonly schemaVersion?: number | undefined; readonly minSchemaVersion?: number | undefined },
  ) => Effect.Effect<FontsPlan, FinError>;
  /**
   * A `media.look` job's inputs (plan 6A Task 12): `snapshot.json`, `manifest.json` and, with
   * `paramsJson`, `params.json` written into `inputDir` (the job's existing `in/`), and the rev
   * snapshotted with the plan hash at every time. `branch` is resolved to its id first.
   */
  readonly prepareMediaJob: (
    projectId: string,
    branch: string,
    timeline: string,
    at: ReadonlyArray<string>,
    inputDir: string,
    fontCache: string | undefined,
    paramsJson: string | undefined,
  ) => Effect.Effect<MediaJobPrepared, FinError>;
  /** `f` on the project's engine (opened on demand) with `branch` resolved to its id and the project's `Roots` JSON (arch D40); `f` resolves to JSON (6B-1 Task 11: `prepareAssetJob`). */
  readonly onBranch: <A>(projectId: string, branch: string, f: (engine: Engine, branch: string, roots: string) => Promise<string>) => Effect.Effect<A, FinError>;
  /** Where the project's asset locations lead (arch D40, `media/roots.ts`): its folder and the server's roots; `undefined` while its folder is not known. Absent (tests): the folder alone. */
  readonly rootsOf?: (projectId: string) => Roots | undefined;
  /** A library or linked folder was added, mapped or removed: every open engine is told (`Engine.setRoots`). */
  readonly rootsChanged?: () => void;
  /** Fails with `PROJECT_NOT_FOUND` unless the project is known (opened on demand). */
  readonly ensure: (projectId: string) => Effect.Effect<void, FinError>;
  /** The chain's view (5A Task 5): open here now; its folder; a branch reference's id. A project closed idle or by `project.close` still counts as open here, with its folder, until it reopens
   * (reopening on demand is the registry's housekeeping: no `project.write`; a device's roots and an agent's or a job's folder stay as they were). */
  readonly isOpen: (projectId: string) => boolean;
  readonly dirOf: (projectId: string) => string | undefined;
  readonly rootOf: (projectId: string) => Effect.Effect<TrustedRoot | undefined, FinError>; // #396 B3: the folder as last opened; opens one never opened here, its errors as they are (#620)
  /** The folders of the projects open here now (a device's roots, 5B Decision 32). */
  readonly openDirs: () => ReadonlyArray<string>;
  /** Every project folder this server knows: open here, closed here, and recorded in `app.db` (read afresh each call). */
  readonly knownDirs: () => ReadonlyArray<string>;
  /** The folder `app.db` records for a project (where it would be reopened from). */
  readonly indexedDirOf: (projectId: string) => string | undefined;
  readonly listing: () => { index: ProjectIndex; live: (id: string) => boolean } | undefined; // `project.list` (#318): `app.db`, engines open now
  readonly resolveBranch: (projectId: string, branch: string) => Effect.Effect<string, FinError>;
  /**
   * Reads of a project open now, never opening one (#1148: the poster run, which must not bring
   * back a project a person closed, nor may its frame job's prepare): one not open is
   * `ENGINE_CLOSED`. `branch` is a branch id.
   */
  readonly whileOpen: Pick<ProjectRegistryShape, "snapshot" | "onBranch" | "prepareMediaJob">;
  /** @internal Tests only: how many live fan-out channels exist. */
  readonly hubCount: () => { ops: number; events: number };
  /** `f` on the project's engine (opened on demand) with its `Roots` JSON, its JSON answer parsed; a panic evicts it (NODE-5: never `engineOf`). */
  readonly on: <A>(projectId: string, f: (engine: Engine, roots: string) => Promise<string>) => Effect.Effect<A, FinError>;
  /**
   * `f` on the engine open now, under its commit lock (no commit or history write in flight),
   * its JSON answer parsed: the orphan matte sweep at open (#363). Never reopens the project:
   * one closed or evicted meanwhile is `ENGINE_CLOSED`. A long call the client never asked
   * for: every call through the registry on the project waits for it rather than answer its
   * `ENGINE_BUSY`, and so do the open's own engine reads outside it (`pastOwnLong`). `f`
   * must use only the engine it is handed: a call back into the registry for the same project
   * would wait on this long call forever.
   */
  readonly locked: <A>(projectId: string, f: (engine: Engine) => Promise<string>) => Effect.Effect<A, FinError>;
  /** @internal Tests only (no production caller: it skips call accounting, the reopen retry and eviction): the engine registered for `projectId`. */
  readonly engineOf: (projectId: string) => Engine | undefined;
}

export interface RegistryOptions {
  /** Per-hub buffer; a subscriber that falls further behind is caught up from the op log. */
  readonly hubCapacity?: number;
  /** Holds the libraries its assets name in use (5D Decision 28; arch D40: by id), and the project's media cache entries (6B-1), while it is open. */
  readonly libraryUse?: (libraryIds: ReadonlyArray<string>, projectId: string) => { release(): void };
  /**
   * An engine with no subscriber and no call in flight (no commit lock held or awaited, no long
   * call) for this long is closed (owner decision on review #11); the next call reopens it.
   * Default `DEFAULT_IDLE_CLOSE_MS`; `0` never closes one.
   */
  readonly idleCloseMs?: number;
  readonly onOpened?: (projectId: string) => void; // 5E Decision 22: a project was loaded (re-derived reviews)
  /** The engine swapped in a rebuilt database (its `rebuilt` event): a seed rebuild's `CATCHING_UP` branches take writes again (#762). */
  readonly onRebuilt?: (projectId: string) => void;
  /** A record was written through `commit` or `history` (6B-1 Task 14: assets used for the first time get a 1080 proxy; NODE-4: merges and picks too). */
  readonly onCommitted?: (projectId: string, committed: CommittedTx) => void;
  /** Asked before `commit` takes the commit lock; a failure commits nothing (6D Decision 27: `media/template-gate.ts`). */
  readonly commitGate?: CommitGate;
  /**
   * A txId the server keeps for itself (6E Task 29: a refresh's revert, `media/refresh-revert.ts`):
   * asked first of every `commit` (dry too) and `history` request, whoever sends it; its error
   * refuses the request, nothing written.
   */
  readonly reservedTxId?: (request: unknown) => FinError | undefined;
  /** The libraries' and linked folders' dirs (arch D40), read on each use; absent: none mapped. */
  readonly rootDirs?: () => RootDirs;
  readonly onRootsChanged?: () => void; // #697: a project opened or closed here, or `rootsChanged` was told (the plugin log scrub's roots)
  /** @internal Tests only (#626): runs after an engine opens a folder, before its root is taken. */
  readonly openedForTest?: (dir: string) => Promise<void>;
}

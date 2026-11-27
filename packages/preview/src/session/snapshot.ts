/**
 * `PreviewSession`: keeps a wasm `Session` (`fin-wasm`, 6F Task 4) current from `snapshot.get` and
 * `ops.subscribe`. This is the API the player and the scheduler build on:
 *
 * ```ts
 * const session = PreviewSession.start({ rpc, projectId, branch, fromSnapshot: Session.fromSnapshot });
 * await session.ready;                 // the first snapshot is in (rejects when it was refused)
 * session.current().frameJson(tl, t);  // always read `current()` afresh: the handle is replaced
 * session.on((e) => …);                // {snapshot, applied, error} events, `epoch` tells the history
 * await session.close();
 * ```
 *
 * **One history at a time.** The session takes `snapshot.get`'s `rev` **and `generation`** together
 * and subscribes with exactly those. `ops.subscribe` ends with `HISTORY_REWOUND` after a rewind or
 * a rebuild, which need not show as a numeric gap (new commits may reuse the old revision numbers),
 * so every ending that may mean "history changed" takes a **new snapshot into a new handle** and
 * the old handle and stream are dropped; items of an old stream are never applied to a new handle.
 * Re-snapshots happen on: `REV_GAP` or `REPLAY_FAILED` from the handle, `HISTORY_REWOUND`
 * (a rewind, a rebuild, or `{reason: EVENTS_LAGGED}`, the server's "events were dropped"),
 * `REV_UNAVAILABLE` from the stream (its start can no longer be served),
 * `ENGINE_CLOSED`, a stream that ends without an error and a transport error (every reconnect).
 * Any other `FinError` (no access, no such project) is final: the session reports it and stops.
 * Snapshots that fail in a row back off 250 ms, 500 ms … 5 s; so do streams that end within
 * 10 s of opening (whatever they applied), from the second one in a row. A stream that stayed
 * open longer reconnects at once.
 *
 * **Pending edits (#321, arch D50).** A `PendingQueue` (`pending.ts`) attaches its hooks
 * (`attach`): it hears every record right after the handle applied it and every handle that
 * replaces another, and while it holds anything a lost stream (a transport error, a stream that
 * ended, `ENGINE_CLOSED`, `SERVER_TIMEOUT`, a lag) does **not** re-snapshot: the session subscribes
 * again from the handle's own rev and generation and keeps the handle, so the records in between
 * arrive and the core rebases the queue over them (a resubscribe emits no `snapshot` event). It
 * asks before each read, not only when the stream ends: an edit made while a snapshot is being
 * read (offline, say, while `snapshot.get` backs off) holds the handle too, and a snapshot that
 * arrives while the handle holds anything is set aside. Only a
 * refusal of that (`HISTORY_REWOUND`, `REV_UNAVAILABLE` or `BASE_REV_AHEAD`, `REV_GAP`,
 * `REPLAY_FAILED`) takes a new snapshot. A stream ended by `REV_UNAVAILABLE` (its start can no
 * longer be served) re-snapshots whether or not anything is pending. `changed()` reports a drawn
 * state that changed without a record (an edit proposed, a drag moved) as a `speculative` event.
 * `close()` tells the queue first (`closed`), so its edits settle and its timers stop (no
 * `speculative` event: the session is closed by then).
 *
 * Listeners never affect the sync loop: one that throws is reported (`reportError`) and the
 * others still hear the event. `close()` settles `ready` (rejecting it with
 * `PREVIEW_SESSION_CLOSED` when no snapshot landed yet) and returns without waiting for a
 * `snapshot.get` in flight.
 *
 * The handle is a structural subset of the wasm `Session`, so tests (and a Node harness) bring a
 * fake. `current()` handles are freed only by `close()`: a replaced handle may still be in use by
 * a render in flight, and wasm-bindgen's finalizer reclaims it.
 */
import type { CommittedTx } from "@finisher/core-types";
import { ERROR_CLASS } from "../generated/error-class.ts";
import { finError, isFinError, type FinErrorLike, type OpsSubscribeParams, type PreviewRpc, type SnapshotGetResult } from "./rpc.ts";

/** What the session needs of `fin-wasm`'s `Session` (which satisfies it). */
export interface SessionHandle {
  readonly rev: number;
  /** The snapshot's generation as JSON; `undefined` when it had none. */
  readonly generation: string | undefined;
  /** One `ops.subscribe` item as JSON; returns the new rev, or throws `REV_GAP` / `REPLAY_FAILED`. */
  apply(committedTxJson: string): number;
  free?(): void;
}

export type FromSnapshot<S extends SessionHandle = SessionHandle> = (projectJson: string, rev: number, generationJson: string | undefined) => S;

/**
 * `revUnavailable`: the stream cannot be served from the rev subscribed from (`REV_UNAVAILABLE`, or
 * `BASE_REV_AHEAD` on a kept handle's resubscribe).
 */
export type ResyncReason = "start" | "revGap" | "replayFailed" | "rewound" | "lagged" | "reconnect" | "revUnavailable";

/** An open union for its readers (arch D39): skip a `type` you do not know. */
export type SessionEvent =
  /** A fresh handle is current (`epoch` counts them from 1). */
  | { readonly type: "snapshot"; readonly epoch: number; readonly rev: number; readonly reason: ResyncReason }
  | { readonly type: "applied"; readonly epoch: number; readonly rev: number }
  /** The drawn state changed without a record: a pending edit or a drag (`PendingQueue`). */
  | { readonly type: "speculative"; readonly epoch: number }
  /** The session stopped: the error is final. */
  | { readonly type: "error"; readonly error: FinErrorLike };

/** What a `PendingQueue` hears of the sync loop (`PreviewSession.attach`). */
export interface SessionHooks<S extends SessionHandle = SessionHandle> {
  /** `handle` applied `record`; called before the record's `applied` event. */
  applied(handle: S, record: CommittedTx): void;
  /**
   * `handle` is current now, replacing `old` (`null` for the first); before its `snapshot` event.
   * `cause`: the code of the error that forced the new read, when one did.
   */
  replaced(handle: S, old: S | null, cause: string | undefined): void;
  /** A stream is opening on `handle`, a new one or the kept one again. */
  opened(handle: S): void;
  /** Whether a lost stream keeps the handle (something is pending). */
  holds(): boolean;
  /** The session is closing: the queue settles what it holds and stops (`PendingQueue.close`). */
  closed(): void;
}

export interface PreviewSessionOptions<S extends SessionHandle = SessionHandle> {
  readonly rpc: Pick<PreviewRpc, "snapshotGet" | "opsSubscribe">;
  readonly projectId: string;
  readonly branch: string;
  readonly fromSnapshot: FromSnapshot<S>;
  /** For tests: resolves after `ms`. */
  readonly sleep?: (ms: number, signal: AbortSignal) => Promise<void>;
  /** For tests: a monotonic clock in ms (default `performance.now`). */
  readonly now?: () => number;
  /** Where a listener's exception goes; default the global `reportError`, else rethrown in a microtask. */
  readonly reportError?: (e: unknown) => void;
}

export const BACKOFF_FIRST_MS = 250;
export const BACKOFF_MAX_MS = 5_000;
/** A stream that ended sooner than this counts towards the reconnect backoff. */
export const HEALTHY_STREAM_MS = 10_000;

/** Codes after which a new snapshot may help; every other coded error is final. */
const RETRYABLE = new Set(["SERVER_TIMEOUT", "ENGINE_CLOSED", "HISTORY_REWOUND", "REV_GAP", "REPLAY_FAILED"]);
/** Endings after which a handle that holds pending edits subscribes again from its own rev. */
const HOLDABLE = new Set<ResyncReason>(["reconnect", "lagged"]);

/** Resolves after `ms`, or at once when `signal` aborts (its timer cleared). */
export const sleepFor = (ms: number, signal: AbortSignal): Promise<void> =>
  new Promise((resolve) => {
    const onAbort = (): void => (clearTimeout(t), resolve());
    const t = setTimeout(() => (signal.removeEventListener("abort", onAbort), resolve()), ms);
    signal.addEventListener("abort", onAbort, { once: true });
  });

const ABORTED = Symbol("aborted");

/** A read that failed, with its error. */
class Failed {
  readonly error: unknown;
  constructor(error: unknown) {
    this.error = error;
  }
}

/** A snapshot read into a new handle, not yet current. */
interface Read<S> {
  readonly handle: S;
  readonly generation: OpsSubscribeParams["generation"];
  readonly rev: number;
}

/** `p`, or `ABORTED` as soon as `signal` aborts (`p` is then left to settle unobserved). */
function orAbort<T>(p: Promise<T>, signal: AbortSignal): Promise<T | typeof ABORTED> {
  if (signal.aborted) return (p.catch(() => {}), Promise.resolve(ABORTED));
  return new Promise((resolve, reject) => {
    const onAbort = (): void => resolve(ABORTED);
    signal.addEventListener("abort", onAbort, { once: true });
    p.then(
      (v) => (signal.removeEventListener("abort", onAbort), resolve(v)),
      (e: unknown) => (signal.removeEventListener("abort", onAbort), reject(e)),
    );
  });
}

const defaultReport = (e: unknown): void => {
  const report = (globalThis as { reportError?: (e: unknown) => void }).reportError;
  if (typeof report === "function") report(e);
  else
    queueMicrotask(() => {
      throw e;
    });
};

function reasonOf(e: unknown): ResyncReason {
  if (!isFinError(e)) return "reconnect";
  if (e.code === "REV_GAP") return "revGap";
  if (e.code === "REPLAY_FAILED") return "replayFailed";
  if (e.code === "REV_UNAVAILABLE" || e.code === "BASE_REV_AHEAD") return "revUnavailable";
  if (e.code === "HISTORY_REWOUND") return (e.details as { reason?: unknown } | undefined)?.reason === "EVENTS_LAGGED" ? "lagged" : "rewound";
  return "reconnect";
}

/**
 * A transport error (no `code`) or a code a new snapshot may cure. A code this page's catalogue
 * does not know (a newer server's) is retried when the server stamped it `unavailable`, and is
 * final otherwise (#323 Task 3b); a known code's rules are `RETRYABLE`'s alone.
 */
const retryable = (e: unknown): boolean => !isFinError(e) || RETRYABLE.has(e.code) || (!Object.hasOwn(ERROR_CLASS, e.code) && e.class === "unavailable");

/**
 * A stream's ending a new snapshot may cure: `retryable`'s, and a start the stream can no longer
 * serve (`REV_UNAVAILABLE`; `BASE_REV_AHEAD` when it was a kept handle's resubscribe). From
 * `snapshot.get` neither is retried, so they cannot loop.
 */
const streamRetryable = (e: unknown, kept: boolean): boolean => retryable(e) || (isFinError(e) && (e.code === "REV_UNAVAILABLE" || (kept && e.code === "BASE_REV_AHEAD")));

export class PreviewSession<S extends SessionHandle = SessionHandle> {
  /** Resolves with the first snapshot taken; rejects with the final error when it was refused. */
  readonly ready: Promise<void>;
  /** Handles taken so far: 1 after the first snapshot, +1 for each re-snapshot. */
  epoch = 0;
  readonly #o: PreviewSessionOptions<S>;
  readonly #abort = new AbortController();
  readonly #listeners = new Set<(e: SessionEvent) => void>();
  #handle: S | null = null;
  #hooks: SessionHooks<S> | null = null;
  #closed = false;
  #done: Promise<void>;
  readonly #failReady: (e: unknown) => void;

  private constructor(o: PreviewSessionOptions<S>) {
    this.#o = o;
    let resolve!: () => void;
    let reject!: (e: unknown) => void;
    this.ready = new Promise<void>((res, rej) => ((resolve = res), (reject = rej)));
    // A caller that only watches events must not trip an unhandled rejection.
    this.ready.catch(() => {});
    this.#failReady = reject;
    this.#done = this.#run(resolve, reject);
  }

  static start<S extends SessionHandle = SessionHandle>(o: PreviewSessionOptions<S>): PreviewSession<S> {
    return new PreviewSession(o);
  }

  /** The handle of the current history. Throws before the first snapshot and after `close()`. */
  current(): S {
    if (this.#handle === null) throw finError("PREVIEW_SESSION_CLOSED", this.#closed ? "the preview session is closed" : "the first snapshot is not in yet", {}, "await session.ready");
    return this.#handle;
  }

  /** Attaches a pending queue's hooks (one at a time); returns the detach. */
  attach(hooks: SessionHooks<S>): () => void {
    if (this.#hooks !== null) throw finError("INVALID_REQUEST", "a pending queue is already attached to this session", {}, "attach one PendingQueue per session");
    this.#hooks = hooks;
    return () => void (this.#hooks === hooks && (this.#hooks = null));
  }

  /** Reports a drawn state that changed without a record (`speculative`), once a snapshot is in. */
  changed(): void {
    if (this.#handle !== null && !this.#closed) this.#emit({ type: "speculative", epoch: this.epoch });
  }

  on(listener: (e: SessionEvent) => void): () => void {
    this.#listeners.add(listener);
    return () => void this.#listeners.delete(listener);
  }

  /** Ends the stream and frees the handle. */
  async close(): Promise<void> {
    if (this.#closed) return this.#done;
    this.#closed = true;
    this.#hook((k) => k.closed());
    this.#abort.abort();
    // A no-op once the first snapshot landed.
    this.#failReady(finError("PREVIEW_SESSION_CLOSED", "the preview session was closed before its first snapshot", {}));
    await this.#done;
    this.#handle?.free?.();
    this.#handle = null;
  }

  #emit(e: SessionEvent): void {
    for (const l of [...this.#listeners]) {
      try {
        l(e);
      } catch (err) {
        (this.#o.reportError ?? defaultReport)(err);
      }
    }
  }

  /** Calls a hook; one that throws is reported and the loop goes on. */
  #hook(f: (h: SessionHooks<S>) => void): void {
    const h = this.#hooks;
    if (h === null) return;
    try {
      f(h);
    } catch (err) {
      (this.#o.reportError ?? defaultReport)(err);
    }
  }

  #holds(): boolean {
    let out = false;
    this.#hook((h) => (out = h.holds()));
    return out;
  }

  /** One `snapshot.get`, or the error it failed with. */
  async #read(signal: AbortSignal): Promise<SnapshotGetResult | Failed | typeof ABORTED> {
    try {
      return await orAbort(this.#o.rpc.snapshotGet({ projectId: this.#o.projectId, branch: this.#o.branch }), signal);
    } catch (error) {
      return new Failed(error);
    }
  }

  /** A snapshot read into a new handle, not yet current. */
  #handleOf(snap: SnapshotGetResult): Read<S> | Failed {
    try {
      if (snap.generation === undefined) throw finError("INVALID_FORMAT", "snapshot.get gave no generation; ops.subscribe needs one (protocol 2)", {}, "use a server that speaks protocol 2");
      const { generation, rev } = snap;
      return { handle: this.#o.fromSnapshot(JSON.stringify(snap.project), rev, JSON.stringify(generation)), generation, rev };
    } catch (error) {
      return new Failed(error);
    }
  }

  async #run(ready: () => void, failed: (e: unknown) => void): Promise<void> {
    const { signal } = this.#abort;
    const sleep = this.#o.sleep ?? sleepFor;
    const now = this.#o.now ?? (() => performance.now());
    let reason: ResyncReason = "start";
    /** Snapshots that failed in a row: back off from the first. */
    let failures = 0;
    /** Streams in a row that ended within `HEALTHY_STREAM_MS`: back off from the second. */
    let short = 0;
    let first = true;
    /**
     * The handle whose stream was lost (a reconnect or a lag), with its generation: subscribed again
     * as it is when it holds pending edits at the time of the next read.
     */
    let lost: { handle: S; generation: OpsSubscribeParams["generation"] } | null = null;
    const keeps = (): boolean => lost !== null && lost.handle === this.#handle && this.#holds();
    /** The code of the error that ended the last stream, for the next handle's hooks. */
    let cause: string | undefined;
    const backoff = async (): Promise<void> => {
      const n = failures > 0 ? failures : short - 1;
      if (n > 0) await sleep(Math.min(BACKOFF_FIRST_MS * 2 ** (n - 1), BACKOFF_MAX_MS), signal);
    };
    const stop = (e: unknown): void => {
      if (first) failed(e);
      if (isFinError(e)) this.#emit({ type: "error", error: e });
    };
    while (!this.#closed) {
      await backoff();
      if (this.#closed) break;
      let next: Read<S> | null = null;
      if (!keeps()) {
        const got = await this.#read(signal);
        if (got === ABORTED || this.#closed) break;
        if (!keeps()) {
          const r = got instanceof Failed ? got : this.#handleOf(got);
          if (r instanceof Failed) {
            if (!retryable(r.error)) return stop(r.error);
            failures++;
            continue;
          }
          next = r;
        } else if (got instanceof Failed) {
          // Edits made while the read was out hold the handle: subscribe again once reachable.
          failures++;
          continue;
        } // else the snapshot is set aside (and makes no handle): the kept one subscribes again

      }
      let handle: S;
      let generation: OpsSubscribeParams["generation"];
      let rev: number;
      const resubscribe = next === null;
      if (next === null) {
        // `keeps()` held, so `lost` is the current handle.
        ({ handle, generation } = lost!);
        rev = handle.rev;
      } else {
        ({ handle, generation, rev } = next);
        const old = this.#handle;
        this.#handle = handle; // the old one is not freed: a render in flight may still hold it
        this.epoch++;
        const h = handle;
        const c = cause;
        this.#hook((k) => k.replaced(h, old, c));
        this.#emit({ type: "snapshot", epoch: this.epoch, rev, reason });
        if (first) ready();
        first = false;
      }
      failures = 0;
      lost = null;
      const epoch = this.epoch;
      const opened = now();
      // One abort per stream, so the old one stops the moment the history is replaced.
      const streamAbort = new AbortController();
      const stopStream = (): void => streamAbort.abort();
      signal.addEventListener("abort", stopStream, { once: true });
      const opening = handle;
      this.#hook((k) => k.opened(opening));
      try {
        for await (const item of this.#o.rpc.opsSubscribe({ projectId: this.#o.projectId, branch: this.#o.branch, fromRev: rev, generation }, streamAbort.signal)) {
          if (this.#closed || this.#handle !== handle) break;
          const applied = handle.apply(JSON.stringify(item satisfies CommittedTx));
          const h = handle;
          this.#hook((k) => k.applied(h, item));
          this.#emit({ type: "applied", epoch, rev: applied });
        }
        reason = "reconnect";
        cause = undefined;
      } catch (e) {
        if (this.#closed) break;
        if (!streamRetryable(e, resubscribe)) return stop(e);
        reason = reasonOf(e);
        cause = isFinError(e) ? e.code : undefined;
      } finally {
        streamAbort.abort();
        signal.removeEventListener("abort", stopStream);
      }
      short = now() - opened < HEALTHY_STREAM_MS ? short + 1 : 0;
      if (HOLDABLE.has(reason)) lost = { handle, generation };
    }
  }
}

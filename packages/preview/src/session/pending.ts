/**
 * `PendingQueue` (#321, arch D50): a client's edits drawn at once and sent one at a time, over the
 * wasm core's pending transactions (`fin-wasm` `Session.propose` … `takeEvents`, plan Tasks 3–4)
 * and a `PreviewSession` it attaches to.
 *
 * ```ts
 * const queue = PendingQueue.attach({ session, rpc, projectId, branch, author, schemaVersion });
 * const { txId, bindings, settled } = queue.propose(ops); // drawn now; `bindings` are speculative
 * await settled;                                          // {rev, bindings}: its record arrived
 * queue.on((n) => …);                                     // resolved, rebased, dropped (a notice)
 * ```
 *
 * - **One sender, one in flight.** The queue alone sends its txs, in queue order, one `tx.commit`
 *   at a time: the head, frozen by `markSent` (every retry sends those bytes). The next one goes
 *   once the head resolved and its answer is in.
 * - **Settlement.** `settled` resolves when the tx's **record arrives on the stream** (one source of
 *   order), with the record's real ids, and rejects with the `FinErrorLike` of a drop: the server's
 *   refusal (`reject`), a conflict in the core's rebase, or a forced re-snapshot. A drop is also a
 *   `dropped` notice: the edit reverts and the editor says so (owner, 2026-11-23). A failed local
 *   prediction never settles a sent tx (`sentUnpredicted`): the server may still commit it.
 * - **The answer** is an acknowledgement and carries the refusals. A transport failure (no code,
 *   `SERVER_TIMEOUT`, `ENGINE_CLOSED`, `ENGINE_BUSY`, or a code this page does not know that the
 *   server stamped `unavailable`) leaves the tx sent: it is sent again with the same form, after a
 *   backoff (250 ms doubling to 5 s) or at once when the stream reopens (which resets the backoff),
 *   until its record or a definitive answer arrives (`commit.rs`: a committed `txId` answers that
 *   commit); there is no cap. Every other coded answer is definitive (`reject`). An answer after
 *   the record is ignored.
 * - **A lost stream** keeps the handle while anything is pending (`PreviewSession`): the records in
 *   between arrive and the core rebases the queue. **A forced re-snapshot** drops every queued tx
 *   (`PENDING_DROPPED {reason: "resync", cause}`, or `"historyChanged"` on another generation;
 *   never sent, so proposing it again is safe); none is proposed again unmapped. The sent one is
 *   **carried** (its row's state): not drawn on the new handle, settled by its own record there, or
 *   by its answer when that answer's generation is the handle's and its rev at or below the
 *   handle's; an answer of another generation drops it with `HISTORY_REWOUND {reason:
 *   "GENERATION"}` (the history it was committed in is gone). It keeps the one in-flight slot: new
 *   edits queue behind it and its record rebases them as another author's. No pending tx is ever
 *   applied to a handle of another epoch.
 * - **Becoming partial.** Once the copy may no longer write (`writable()`: `NEWER_FORMAT`, the
 *   final `SERVER_TOO_OLD`), the queued txs drop with that error; the sent one waits for its own.
 * - **Drags** (Task 6): `setTransient` and `clearTransient` pass to the core (drawn, never sent,
 *   in neither hash) and are set again on a new handle.
 * - **Close.** `close()`, or the session's own close, rejects every unsettled `settled` with
 *   `PREVIEW_SESSION_CLOSED`, withdraws the queued txs and the drags from the core (redrawn: the
 *   sent one stays, as the server may still commit it), and stops every send and backoff; a
 *   `propose` or `setTransient` after it throws `PREVIEW_SESSION_CLOSED`.
 * - **A failed freeze.** A `markSent` that throws something other than a `FinError` (a wasm trap)
 *   drops the head with `INTERNAL` (the trap reported) and the queue goes on.
 *
 * Listeners never affect the queue: one that throws is reported (`reportError`). Every reader of
 * the core's events and rows skips a `type` or `state` it does not know (arch D39).
 */
import type { ErrorDetails } from "@finisher/contracts";
import type { CommittedTx, Generation, PendingEvent, PendingProposed, PendingRow, PendingSendForm } from "@finisher/core-types";
import { ERROR_CLASS } from "../generated/error-class.ts";
import { finError, isFinError, type ClientRpc, type FinErrorLike, type TxCommitParams } from "./rpc.ts";
import { BACKOFF_FIRST_MS, BACKOFF_MAX_MS, type PreviewSession, type SessionHandle, sleepFor } from "./snapshot.ts";
import type { WritableHandle } from "./write.ts";

/** What the queue needs of `fin-wasm`'s `Session` (which satisfies it). */
export interface PendingHandle extends SessionHandle, WritableHandle {
  /** `{txId, author, branch, schemaVersion, ops}` → `PendingProposed` JSON; throws, queueing nothing. */
  propose(txJson: string): string;
  withdraw(txId: string): void;
  /** `PendingRow[]` JSON, in queue order. */
  pending(): string;
  /** Freezes the head's send form and returns it (`PendingSendForm` JSON). */
  markSent(txId: string): string;
  reject(txId: string, errorJson: string): void;
  /** `PendingEvent[]` JSON since the last call. */
  takeEvents(): string;
  setTransient(key: string, opsJson: string): void;
  clearTransient(key: string): void;
}

/** What `settled` resolves with: the record's rev and its real ids. */
export interface Settled {
  readonly rev: number;
  readonly bindings: Readonly<Record<string, string>>;
}

export interface Proposal {
  readonly txId: string;
  /** Placeholder to speculative id: valid in this client only, until `settled`. */
  readonly bindings: Readonly<Record<string, string>>;
  readonly settled: Promise<Settled>;
}

/** An open union for its readers (arch D39). */
export type PendingNotice =
  | { readonly type: "resolved"; readonly txId: string; readonly rev: number; readonly bindings: Readonly<Record<string, string>> }
  | { readonly type: "rebased"; readonly txId: string }
  /** The edit reverted: `error` says why, `because` names the tx it followed from. */
  | { readonly type: "dropped"; readonly txId: string; readonly error: FinErrorLike; readonly because?: string };

/** A pending tx's row: the carried one first (`carried`, a state of this queue's), then the core's in queue order. */
export interface QueueRow {
  readonly txId: string;
  /** `PendingState`, or `carried`: sent from a handle a new snapshot replaced, waiting for its answer. */
  readonly state: string;
}

export interface PendingQueueOptions<S extends PendingHandle> {
  readonly session: PreviewSession<S>;
  readonly rpc: Pick<ClientRpc, "txCommit">;
  readonly projectId: string;
  readonly branch: string;
  readonly author: string;
  /** The model schema the edits are written in (the client's own). */
  readonly schemaVersion: number;
  /** Default `crypto.randomUUID`. */
  readonly newTxId?: () => string;
  /** For tests: resolves after `ms`, or once `signal` aborts (the queue's close). */
  readonly sleep?: (ms: number, signal: AbortSignal) => Promise<void>;
  readonly reportError?: (e: unknown) => void;
}

interface Entry {
  readonly txId: string;
  readonly resolve: (s: Settled) => void;
  readonly reject: (e: FinErrorLike) => void;
  done: boolean;
  /** The frozen send form (JSON), once sent. */
  form?: string;
  /** Its answer, once in. */
  ack?: CommittedTx;
  /** A transport failure: waiting to be sent again. */
  lost: boolean;
  attempts: number;
  /** Counts sends: a backoff that woke after a later send does nothing. */
  sends: number;
}

/** Codes a tx is sent again after (besides none, and an unknown one stamped `unavailable`). */
const TRANSPORT = new Set(["SERVER_TIMEOUT", "ENGINE_CLOSED", "ENGINE_BUSY"]);

/** No answer that decides: the tx stays sent and goes again. */
const transport = (e: unknown): boolean => !isFinError(e) || TRANSPORT.has(e.code) || (!Object.hasOwn(ERROR_CLASS, e.code) && e.class === "unavailable");

const defaultReport = (e: unknown): void => {
  const report = (globalThis as { reportError?: (e: unknown) => void }).reportError;
  if (typeof report === "function") report(e);
  else
    queueMicrotask(() => {
      throw e;
    });
};

const parseGeneration = (json: string | undefined): Generation | undefined => (json === undefined ? undefined : (JSON.parse(json) as Generation));
const sameGeneration = (a: Generation | undefined, b: Generation | undefined): boolean => a !== undefined && b !== undefined && a.incarnation === b.incarnation && a.n === b.n;

/** `reason`: why a queued tx was dropped by a re-snapshot (`cause` the code that forced it) or a withdraw. */
function dropped(reason: "resync" | "historyChanged" | "withdrawn", txId: string, cause?: string): FinErrorLike {
  const message =
    reason === "withdrawn"
      ? `the pending edit ${txId} was withdrawn before it was sent`
      : reason === "resync"
        ? `the branch was read again, so the pending edit ${txId} could not be kept: it was not sent`
        : `the branch's history changed, so the pending edit ${txId} was not sent`;
  const details = (cause === undefined ? { reason } : { reason, cause }) satisfies ErrorDetails["PENDING_DROPPED"];
  return finError("PENDING_DROPPED", message, details, reason === "withdrawn" ? undefined : "make the edit again on the branch as it is now");
}

/** A carried tx answered on a history that is gone: the store's own refusal of such a commit. */
function rewound(branch: string, rev: number, now: Generation | undefined, sent: Generation | undefined): FinErrorLike {
  // The shape of fin-store's own refusal (finisherd's `rewoundAt`, which the page cannot import).
  const details = {
    branch,
    rev,
    reason: "GENERATION",
    ...(now === undefined ? {} : { generation: now.n, incarnation: now.incarnation }),
    ...(sent === undefined ? {} : { expected: sent.n, expectedIncarnation: sent.incarnation }),
  } satisfies ErrorDetails["HISTORY_REWOUND"];
  return finError("HISTORY_REWOUND", `the history of ${branch} the edit was committed in was rewound or rebuilt`, details, `read ${branch} again and make the edit there`);
}

/** The error object `reject` decodes (`{code, message, details, fix?, class?}`). */
const errorJson = (e: FinErrorLike): string =>
  JSON.stringify({ code: e.code, message: e.message ?? "", details: e.details ?? {}, ...(e.fix === undefined ? {} : { fix: e.fix }), ...(e.class === undefined ? {} : { class: e.class }) });

export class PendingQueue<S extends PendingHandle = PendingHandle> {
  readonly #o: PendingQueueOptions<S>;
  readonly #entries = new Map<string, Entry>();
  readonly #listeners = new Set<(n: PendingNotice) => void>();
  readonly #transients = new Map<string, string>();
  readonly #detach: () => void;
  /** Aborts every backoff at close. */
  readonly #abort = new AbortController();
  /** The txId whose `tx.commit` is out. */
  #inflight: string | null = null;
  /** The sent tx of a replaced handle, until it settles. */
  #carried: Entry | null = null;
  #closed = false;

  private constructor(o: PendingQueueOptions<S>) {
    this.#o = o;
    this.#detach = o.session.attach({
      applied: (h, rec) => this.#applied(h, rec),
      replaced: (h, old, cause) => this.#replaced(h, old, cause),
      opened: () => this.#reopened(),
      holds: () => this.#entries.size > 0,
      closed: () => this.close(),
    });
  }

  static attach<S extends PendingHandle>(o: PendingQueueOptions<S>): PendingQueue<S> {
    return new PendingQueue(o);
  }

  /** Draws `ops` as a new tx and queues it; throws the core's refusal, queueing nothing. */
  propose(ops: readonly unknown[]): Proposal {
    this.#open();
    const handle = this.#o.session.current();
    const txId = (this.#o.newTxId ?? (() => crypto.randomUUID()))();
    const { author, branch, schemaVersion } = this.#o;
    const out = JSON.parse(handle.propose(JSON.stringify({ txId, author, branch, schemaVersion, ops }))) as PendingProposed;
    let resolve!: (s: Settled) => void;
    let reject!: (e: FinErrorLike) => void;
    const settled = new Promise<Settled>((res, rej) => ((resolve = res), (reject = rej)));
    // A caller that only listens to notices must not trip an unhandled rejection.
    settled.catch(() => {});
    this.#entries.set(out.txId, { txId: out.txId, resolve, reject, done: false, lost: false, attempts: 0, sends: 0 });
    this.#drain(handle);
    this.#o.session.changed();
    this.#pump();
    return { txId: out.txId, bindings: { ...out.bindings }, settled };
  }

  /** Removes a queued tx the user undid before it was sent (its `settled` rejects `withdrawn`). */
  withdraw(txId: string): void {
    if (this.#closed) return;
    const handle = this.#o.session.current();
    handle.withdraw(txId);
    this.#settle(txId, (e) => e.reject(dropped("withdrawn", txId)));
    this.#drain(handle);
    this.#o.session.changed();
    this.#pump();
  }

  /** Sets the drag overlay `key` (`"self"` for the local drag) to `ops`: drawn, never sent. */
  setTransient(key: string, ops: readonly unknown[]): void {
    this.#open();
    const json = JSON.stringify(ops);
    this.#o.session.current().setTransient(key, json);
    this.#transients.set(key, json);
    this.#o.session.changed();
  }

  clearTransient(key: string): void {
    if (this.#closed) return;
    this.#o.session.current().clearTransient(key);
    this.#transients.delete(key);
    this.#o.session.changed();
  }

  rows(): QueueRow[] {
    const out: QueueRow[] = this.#carried === null ? [] : [{ txId: this.#carried.txId, state: "carried" }];
    let handle: S;
    try {
      handle = this.#o.session.current();
    } catch {
      return out;
    }
    for (const r of JSON.parse(handle.pending()) as PendingRow[]) if (this.#entries.has(r.txId)) out.push({ txId: r.txId, state: r.state });
    return out;
  }

  on(listener: (n: PendingNotice) => void): () => void {
    this.#listeners.add(listener);
    return () => void this.#listeners.delete(listener);
  }

  /**
   * Detaches and stops: every unsettled `settled` rejects `PREVIEW_SESSION_CLOSED`, the queued
   * txs and the drags leave the core (the sent one stays: the server may still commit it), and
   * no send or backoff goes on.
   */
  close(): void {
    if (this.#closed) return;
    this.#closed = true;
    this.#detach();
    this.#abort.abort();
    let handle: S | undefined;
    try {
      handle = this.#o.session.current();
    } catch {
      // closed before its first snapshot: nothing is drawn
    }
    if (handle !== undefined) {
      for (const r of JSON.parse(handle.pending()) as PendingRow[]) {
        if (r.state !== "queued" || !this.#entries.has(r.txId)) continue;
        try {
          handle.withdraw(r.txId);
        } catch {
          // dropped meanwhile as a dependant
        }
      }
      for (const key of this.#transients.keys()) handle.clearTransient(key);
      handle.takeEvents(); // the withdrawals': the entries settle below
    }
    this.#transients.clear();
    const closed = finError("PREVIEW_SESSION_CLOSED", "the pending queue was closed", {});
    for (const e of this.#entries.values()) if (!e.done) ((e.done = true), e.reject(closed));
    this.#entries.clear();
    this.#carried = null;
    this.#o.session.changed();
  }

  /** Throws `PREVIEW_SESSION_CLOSED` once closed. */
  #open(): void {
    if (this.#closed) throw finError("PREVIEW_SESSION_CLOSED", "the pending queue is closed", {}, "attach a new PendingQueue to an open session");
  }

  #emit(n: PendingNotice): void {
    for (const l of [...this.#listeners]) {
      try {
        l(n);
      } catch (err) {
        (this.#o.reportError ?? defaultReport)(err);
      }
    }
  }

  /** Settles `txId`'s entry once with `f` and forgets it. */
  #settle(txId: string, f: (e: Entry) => void): void {
    const e = this.#entries.get(txId);
    if (e === undefined || e.done) return;
    e.done = true;
    this.#entries.delete(txId);
    if (this.#carried === e) this.#carried = null;
    f(e);
  }

  #resolved(txId: string, rev: number, bindings: Readonly<Record<string, string>>): void {
    if (!this.#entries.has(txId)) return;
    this.#settle(txId, (e) => e.resolve({ rev, bindings }));
    this.#emit({ type: "resolved", txId, rev, bindings });
  }

  #dropped(txId: string, error: FinErrorLike, because?: string): void {
    if (!this.#entries.has(txId)) return;
    this.#settle(txId, (e) => e.reject(error));
    this.#emit(because === undefined ? { type: "dropped", txId, error } : { type: "dropped", txId, error, because });
  }

  /** The core's events since the last drain (an open union: unknown types are skipped). */
  #drain(handle: S): void {
    for (const ev of JSON.parse(handle.takeEvents()) as Array<PendingEvent | { type: string }>) {
      const e = ev as PendingEvent;
      if (e.type === "resolved") this.#resolved(e.txId, e.rev, e.bindings);
      else if (e.type === "dropped") this.#dropped(e.txId, e.error as FinErrorLike, e.because ?? undefined);
      else if (e.type === "rebased" && this.#entries.has(e.txId)) this.#emit({ type: "rebased", txId: e.txId });
    }
  }

  /**
   * Drops every queued tx of `handle` with `error`, front to back (the core drops what named
   * them), then redraws: the player must not keep drawing edits whose notices say they reverted.
   */
  #dropQueued(handle: S, error: FinErrorLike): void {
    let any = false;
    for (const r of JSON.parse(handle.pending()) as PendingRow[]) {
      if (r.state !== "queued" || !this.#entries.has(r.txId)) continue;
      try {
        handle.withdraw(r.txId);
      } catch {
        // dropped meanwhile as a dependant: its own event says so
      }
      any = true;
      this.#dropped(r.txId, error);
      this.#drain(handle);
    }
    if (any) this.#o.session.changed();
  }

  #applied(handle: S, rec: CommittedTx): void {
    this.#drain(handle);
    const c = this.#carried;
    if (c !== null && rec.tx?.txId === c.txId) this.#resolved(c.txId, rec.rev, { ...rec.bindings });
    try {
      handle.writable();
    } catch (e) {
      // The copy became partial (or the server cannot read its edits): nothing queued can go.
      if (isFinError(e)) this.#dropQueued(handle, e);
    }
    this.#pump();
  }

  #replaced(handle: S, old: S | null, cause: string | undefined): void {
    if (old !== null) {
      const same = sameGeneration(parseGeneration(old.generation), parseGeneration(handle.generation));
      for (const e of [...this.#entries.values()]) {
        if (e === this.#carried) continue;
        if (e.form !== undefined) this.#carried = e;
        else this.#dropped(e.txId, dropped(same ? "resync" : "historyChanged", e.txId, cause));
      }
    }
    for (const [key, json] of [...this.#transients]) {
      try {
        handle.setTransient(key, json);
      } catch {
        this.#transients.delete(key); // it named what the new handle does not hold
      }
    }
    const c = this.#carried;
    if (c !== null && c.ack !== undefined) this.#judgeCarried(c, handle);
    else if (c !== null && this.#inflight === null) this.#send(c);
  }

  /** A carried tx's answer against the current handle: resolve, wait for its record, or drop. */
  #judgeCarried(c: Entry, handle: S): void {
    const ack = c.ack!;
    const sent = (JSON.parse(c.form!) as PendingSendForm).generation as Generation | undefined;
    const now = parseGeneration(handle.generation);
    if (!sameGeneration(sent, now)) this.#dropped(c.txId, rewound(this.#o.branch, ack.rev, now, sent));
    else if (ack.rev <= handle.rev) this.#resolved(c.txId, ack.rev, { ...ack.bindings });
  }

  /** A stream reopened: a tx waiting to go again goes now, its backoff reset. */
  #reopened(): void {
    const lost = this.#carried ?? [...this.#entries.values()].find((e) => e.lost);
    if (lost?.lost !== true) return;
    lost.attempts = 0;
    if (this.#inflight === null) this.#send(lost);
  }

  /** Sends the head when nothing is out (and nothing is carried). */
  #pump(): void {
    if (this.#closed || this.#inflight !== null || this.#carried !== null) return;
    let handle: S;
    try {
      handle = this.#o.session.current();
    } catch {
      return;
    }
    const head = (JSON.parse(handle.pending()) as PendingRow[])[0];
    const entry = head === undefined ? undefined : this.#entries.get(head.txId);
    if (head === undefined || entry === undefined || head.state !== "queued") return;
    try {
      entry.form = handle.markSent(head.txId);
    } catch (e) {
      if (isFinError(e)) return this.#dropQueued(handle, e);
      // Not the core's refusal (a wasm trap): the head cannot be frozen, so it goes and the rest go on.
      (this.#o.reportError ?? defaultReport)(e);
      try {
        handle.withdraw(head.txId);
      } catch {
        // already gone from the core
      }
      this.#dropped(head.txId, finError("INTERNAL", `the pending edit ${head.txId} could not be prepared for sending`, { txId: head.txId, cause: String(e) }));
      this.#drain(handle);
      this.#o.session.changed();
      return this.#pump();
    }
    this.#send(entry);
  }

  #send(entry: Entry): void {
    this.#inflight = entry.txId;
    entry.lost = false;
    entry.attempts++;
    entry.sends++;
    const form = JSON.parse(entry.form!) as PendingSendForm;
    const params = {
      projectId: this.#o.projectId,
      tx: form.tx,
      generation: form.generation,
      ...(form.seenGeneration === undefined || form.seenGeneration === null ? {} : { seenGeneration: form.seenGeneration }),
    } as TxCommitParams;
    let answer: Promise<CommittedTx>;
    try {
      answer = Promise.resolve(this.#o.rpc.txCommit(params));
    } catch (e) {
      answer = Promise.reject(e);
    }
    answer
      .then(
        (ack) => this.#answered(entry, ack),
        (e: unknown) => this.#failed(entry, e),
      )
      .catch((e: unknown) => (this.#o.reportError ?? defaultReport)(e))
      .finally(() => {
        if (this.#inflight === entry.txId) this.#inflight = null;
        if (entry.lost && !entry.done) void this.#retryLater(entry);
        this.#pump();
      });
  }

  #answered(entry: Entry, ack: CommittedTx): void {
    if (entry.done || this.#closed) return;
    entry.ack = ack;
    if (entry === this.#carried) this.#judgeCarried(entry, this.#o.session.current());
  }

  #failed(entry: Entry, e: unknown): void {
    if (entry.done || this.#closed) return;
    if (transport(e)) return void (entry.lost = true);
    const error = e as FinErrorLike;
    const handle = this.#o.session.current();
    const schema = (JSON.parse(entry.form!) as PendingSendForm).tx.schemaVersion;
    if (entry === this.#carried) {
      try {
        handle.serverRefused(JSON.stringify({ code: error.code, details: error.details }), schema);
      } catch (final) {
        if (isFinError(final)) this.#dropQueued(handle, final);
      }
      this.#dropped(entry.txId, error);
      return;
    }
    handle.reject(entry.txId, errorJson(error));
    this.#drain(handle);
    this.#dropped(entry.txId, error);
    this.#o.session.changed();
    // A final refusal (`SERVER_TOO_OLD`): `reject` returned, and the copy may no longer write, so the
    // queued txs go now with that error (redrawn), not when the next `markSent` refuses.
    try {
      handle.writable();
    } catch (e) {
      if (isFinError(e)) this.#dropQueued(handle, e);
    }
  }

  async #retryLater(entry: Entry): Promise<void> {
    const ms = Math.min(BACKOFF_FIRST_MS * 2 ** (entry.attempts - 1), BACKOFF_MAX_MS);
    const sends = entry.sends;
    await (this.#o.sleep ?? sleepFor)(ms, this.#abort.signal);
    if (entry.sends === sends && entry.lost && !entry.done && !this.#closed && this.#inflight === null) this.#send(entry);
  }
}

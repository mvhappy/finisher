/** A scripted `PreviewRpc` and a fake wasm `Session`, for the session and capability tests. */
import type { CommittedTx } from "@finisher/core-types";
import type { FinErrorLike, JobWatchEvent, MediaProxyResult, MediaUrlParams, MediaUrlResult, OpsSubscribeParams, PreviewRpc, SnapshotGetParams, SnapshotGetResult, TxCommitParams, TxGetParams, TxGetWire } from "../../src/session/rpc.ts";

/** One live `ops.subscribe` call: push items, end it or fail it from the test. */
export class FakeStream {
  readonly aborted: Promise<void>;
  isAborted = false;
  #queue: Array<{ item: CommittedTx } | { end: true } | { error: unknown }> = [];
  #wake: (() => void) | null = null;
  readonly params: OpsSubscribeParams;
  constructor(params: OpsSubscribeParams, signal: AbortSignal) {
    this.params = params;
    this.aborted = new Promise((resolve) =>
      signal.addEventListener("abort", () => {
        this.isAborted = true;
        this.#wake?.();
        resolve();
      }),
    );
  }
  push(rev: number): void {
    this.pushRecord(tx(rev));
  }
  /** A whole record (`record(rev, txId)` for an own one). */
  pushRecord(item: CommittedTx): void {
    this.#queue.push({ item });
    this.#wake?.();
  }
  end(): void {
    this.#queue.push({ end: true });
    this.#wake?.();
  }
  fail(error: unknown): void {
    this.#queue.push({ error });
    this.#wake?.();
  }
  async *iterate(): AsyncGenerator<CommittedTx> {
    for (;;) {
      const next = this.#queue.shift();
      if (next === undefined) {
        if (this.isAborted) return;
        await new Promise<void>((r) => (this.#wake = r));
        this.#wake = null;
        continue;
      }
      if ("end" in next) return;
      if ("error" in next) throw next.error;
      yield next.item;
    }
  }
}

export const tx = (rev: number): CommittedTx => ({ rev, id: `tx${rev}` }) as unknown as CommittedTx;

export const gen = (n: number, incarnation = "inc-1") => ({ incarnation, n });

/** A record of the tx `txId` at `rev`, with its real `bindings`. */
export const record = (rev: number, txId: string, bindings: Record<string, string> = {}): CommittedTx => ({ rev, id: `tx${rev}`, tx: { txId }, bindings }) as unknown as CommittedTx;

export function finErr(code: string, details: Record<string, unknown> = {}): FinErrorLike {
  return { code, message: code, details };
}

export class FakeRpc implements PreviewRpc {
  readonly snapshotCalls: SnapshotGetParams[] = [];
  readonly streams: FakeStream[] = [];
  readonly urlCalls: MediaUrlParams[] = [];
  /**
   * Answers of `snapshotGet`, consumed in order (the last one repeats); an `Error`-like is thrown,
   * `"hang"` never settles, a function is called for the answer (a gate a test opens).
   */
  snapshots: Array<SnapshotGetResult | FinErrorLike | Error | "hang" | (() => Promise<SnapshotGetResult>)> = [];
  mintUrl: (p: MediaUrlParams, n: number) => MediaUrlResult | Promise<MediaUrlResult> = () => {
    throw new Error("no mintUrl");
  };
  readonly commitCalls: TxCommitParams[] = [];
  /** `tx.commit`'s answer to its `n`th call (1-based): a record, or it throws. */
  commit: (p: TxCommitParams, n: number) => CommittedTx | Promise<CommittedTx> = () => {
    throw new Error("no commit scripted");
  };
  async txCommit(p: TxCommitParams): Promise<CommittedTx> {
    this.commitCalls.push(p);
    return this.commit(p, this.commitCalls.length);
  }
  readonly getCalls: TxGetParams[] = [];
  /** `tx.get`'s answer to its `n`th call (1-based), or it throws. */
  get: (p: TxGetParams, n: number) => TxGetWire | Promise<TxGetWire> = () => {
    throw new Error("no txGet scripted");
  };
  async txGet(p: TxGetParams): Promise<TxGetWire> {
    this.getCalls.push(p);
    return this.get(p, this.getCalls.length);
  }
  async snapshotGet(p: SnapshotGetParams): Promise<SnapshotGetResult> {
    this.snapshotCalls.push(p);
    const i = Math.min(this.snapshotCalls.length - 1, this.snapshots.length - 1);
    const answer = this.snapshots[i];
    if (answer === undefined) throw new Error("no snapshot scripted");
    if (answer === "hang") return new Promise<never>(() => {});
    if (typeof answer === "function") return answer();
    if (answer instanceof Error || "code" in answer) throw answer;
    return answer;
  }
  opsSubscribe(p: OpsSubscribeParams, signal: AbortSignal): AsyncIterable<CommittedTx> {
    const s = new FakeStream(p, signal);
    this.streams.push(s);
    return s.iterate();
  }
  async mediaUrl(p: MediaUrlParams): Promise<MediaUrlResult> {
    this.urlCalls.push(p);
    return this.mintUrl(p, this.urlCalls.length);
  }
  async mediaProxy(): Promise<MediaProxyResult> {
    throw new Error("no media.proxy here (the decoder pool's tests have their own fake)");
  }
  jobsWatch(): AsyncIterable<JobWatchEvent> {
    throw new Error("no jobs.watch here (the decoder pool's tests have their own fake)");
  }
  async mediaPcm(): Promise<never> {
    throw new Error("no media.pcm here (the feeder's tests have their own fake)");
  }
  async mediaPreviewFrames(): Promise<never> {
    throw new Error("no media.previewFrames here (the provider's tests have their own fake)");
  }
  async mediaTemplateVerdict(): Promise<never> {
    throw new Error("no media.templateVerdict here (the Lottie host's tests take verdicts as given)");
  }

  async mediaSvgVerdict(): Promise<never> {
    throw new Error("no media.svgVerdict here (the compositor provider's tests give their own)");
  }

  async fontsUrl(): Promise<never> {
    throw new Error("no fonts.url here (the compositor provider's tests give their own)");
  }
}

/** A `SessionHandle` over `{project: string}` JSON: apply takes only `rev + 1`, as the wasm one. */
export class FakeSession {
  readonly applied: number[] = [];
  freed = false;
  rev: number;
  readonly project: string;
  readonly generation: string | undefined;
  constructor(project: string, rev: number, generation: string | undefined) {
    this.project = project;
    this.rev = rev;
    this.generation = generation;
  }
  apply(json: string): number {
    const got = (JSON.parse(json) as { rev: number }).rev;
    if (got !== this.rev + 1) throw finErr("REV_GAP", { have: this.rev, got });
    this.rev = got;
    this.applied.push(got);
    return got;
  }
  free(): void {
    this.freed = true;
  }
}

export function fakeFactory(): { sessions: FakeSession[]; fromSnapshot: (p: string, r: number, g: string | undefined) => FakeSession } {
  const sessions: FakeSession[] = [];
  return {
    sessions,
    fromSnapshot: (p, r, g) => {
      const s = new FakeSession(JSON.parse(p) as string, r, g);
      sessions.push(s);
      return s;
    },
  };
}

interface FakeEntry {
  readonly txId: string;
  readonly ops: unknown;
  /** The model schema it was written in (`propose`'s `schemaVersion`). */
  readonly schemaVersion: number;
  state: "queued" | "sent" | "sentUnpredicted";
}

/**
 * As `fin-wasm`'s `final_refusal` (`session.rs`): a refusal is final when the server cannot read
 * an edit at `schema` at all, `SERVER_TOO_OLD {serverSchema}` or the `SCHEMA_VERSION {expected}`
 * of a server before #720, below the client's schema; then the copy's own `SERVER_TOO_OLD`.
 */
function finalRefusal(e: { code: string; details?: Record<string, unknown> }, schema: number): FinErrorLike | undefined {
  const int = (k: string): number | undefined => (Number.isInteger(e.details?.[k]) ? (e.details![k] as number) : undefined);
  const pair = e.code === "SERVER_TOO_OLD" ? [int("serverSchema"), int("clientSchema") ?? schema] : e.code === "SCHEMA_VERSION" ? [int("expected"), schema] : undefined;
  const [server, client] = pair ?? [];
  return server !== undefined && client !== undefined && server < client ? finErr("SERVER_TOO_OLD", { serverSchema: server, clientSchema: client }) : undefined;
}

/**
 * A `FakeSession` with the pending core's surface (`fin-wasm`'s `propose` … `takeEvents`), as a
 * script: own records resolve, every other record reports the rest `rebased`, `dropOn` drops a tx
 * when the next record arrives (a rebase conflict), `unpredictOn` fails a sent one's prediction.
 */
export class FakePendingSession extends FakeSession {
  readonly entries: FakeEntry[] = [];
  readonly proposed: string[] = [];
  readonly withdrawn: string[] = [];
  readonly rejected: Array<{ txId: string; error: unknown }> = [];
  readonly refused: string[] = [];
  readonly transients = new Map<string, string>();
  #events: unknown[] = [];
  /** Thrown by `writable()` (and so by `propose` and `markSent`) while set. */
  notWritable: FinErrorLike | undefined;
  /** A tx dropped with `error` at the next foreign record. */
  dropOn = new Map<string, FinErrorLike>();
  unpredictOn = new Set<string>();
  /** Thrown once by the next `markSent` (a wasm trap, say: not a `FinError`). */
  markSentThrows: unknown;
  /** Extra events the next `takeEvents` reports (an unknown type, say). */
  extra: unknown[] = [];

  #at(txId: string): number {
    return this.entries.findIndex((e) => e.txId === txId);
  }
  writable(): void {
    if (this.notWritable !== undefined) throw this.notWritable;
  }
  sendFloor(): number | undefined {
    return undefined;
  }
  /** As the core's: a final refusal (`finalRefusal`) makes the copy read-only and is thrown. */
  serverRefused(errorJson: string, schemaVersion: number): void {
    this.refused.push(errorJson);
    const final = finalRefusal(JSON.parse(errorJson) as { code: string; details?: Record<string, unknown> }, schemaVersion);
    if (final === undefined) return;
    this.notWritable = final;
    throw final;
  }
  propose(json: string): string {
    this.writable();
    const p = JSON.parse(json) as { txId: string; schemaVersion: number; ops: Array<{ id?: unknown }> };
    if (p.ops.some((o) => o.id === "$bad")) throw finErr("NOT_FOUND", { what: "item" });
    this.proposed.push(json);
    this.entries.push({ txId: p.txId, ops: p.ops, schemaVersion: p.schemaVersion, state: "queued" });
    const bindings = Object.fromEntries(p.ops.flatMap((o) => (typeof o.id === "string" && o.id.startsWith("$") ? [[o.id, `spec-${p.txId}`]] : [])));
    return JSON.stringify({ txId: p.txId, bindings });
  }
  withdraw(txId: string): void {
    const i = this.#at(txId);
    if (i < 0 || this.entries[i]!.state !== "queued") throw finErr("NOT_FOUND", { txId });
    this.entries.splice(i, 1);
    this.withdrawn.push(txId);
  }
  pending(): string {
    return JSON.stringify(this.entries.map((e) => ({ txId: e.txId, state: e.state, argsHash: `blake3:${e.txId}`, proposedRev: this.rev })));
  }
  markSent(txId: string): string {
    this.writable();
    const trap = this.markSentThrows;
    if (trap !== undefined) {
      this.markSentThrows = undefined;
      throw trap;
    }
    const e = this.entries[0];
    if (e === undefined || e.txId !== txId || e.state !== "queued") throw finErr("INVALID_REQUEST", { txId });
    e.state = "sent";
    return JSON.stringify({ tx: { txId, ops: e.ops, baseRev: this.rev, schemaVersion: e.schemaVersion }, generation: this.generation === undefined ? undefined : JSON.parse(this.generation) });
  }
  reject(txId: string, errorJson: string): void {
    const i = this.#at(txId);
    if (i < 0) throw finErr("NOT_FOUND", { txId });
    const [gone] = this.entries.splice(i, 1);
    const error = JSON.parse(errorJson) as FinErrorLike;
    this.rejected.push({ txId, error });
    this.#events.push({ type: "dropped", txId, error });
    // As the core's `reject`: a final refusal returns, and from then on the copy may not write.
    this.notWritable ??= finalRefusal(error as { code: string; details?: Record<string, unknown> }, gone!.schemaVersion);
  }
  override apply(json: string): number {
    const rev = super.apply(json);
    const rec = JSON.parse(json) as { tx?: { txId?: string }; bindings?: Record<string, string> };
    const own = this.#at(rec.tx?.txId ?? "");
    if (own >= 0) {
      this.entries.splice(own, 1);
      this.#events.push({ type: "resolved", txId: rec.tx!.txId, rev, bindings: rec.bindings ?? {} });
    }
    for (const e of [...this.entries]) {
      const drop = own < 0 ? this.dropOn.get(e.txId) : undefined;
      if (drop !== undefined) {
        this.entries.splice(this.#at(e.txId), 1);
        this.#events.push({ type: "dropped", txId: e.txId, error: drop });
      } else {
        if (e.state === "sent" && this.unpredictOn.has(e.txId)) e.state = "sentUnpredicted";
        this.#events.push({ type: "rebased", txId: e.txId });
      }
    }
    return rev;
  }
  takeEvents(): string {
    const out = [...this.#events, ...this.extra];
    this.#events = [];
    this.extra = [];
    return JSON.stringify(out);
  }
  setTransient(key: string, opsJson: string): void {
    this.transients.set(key, opsJson);
  }
  clearTransient(key: string): void {
    this.transients.delete(key);
  }
  speculativeHash(): string {
    return `spec:${this.entries.map((e) => e.txId).join(",")}`;
  }
}

export function fakePendingFactory(): { sessions: FakePendingSession[]; fromSnapshot: (p: string, r: number, g: string | undefined) => FakePendingSession } {
  const sessions: FakePendingSession[] = [];
  return {
    sessions,
    fromSnapshot: (p, r, g) => {
      const s = new FakePendingSession(JSON.parse(p) as string, r, g);
      sessions.push(s);
      return s;
    },
  };
}

/**
 * A `tx.commit` that dedupes by txId as the store does (`commit.rs`: a committed txId answers that
 * commit), losing the first call's reply `before` or `after` it committed.
 */
export function dedupingCommit(head: number, lose: "before" | "after"): { commit: (p: TxCommitParams, n: number) => CommittedTx; committed: CommittedTx[] } {
  const byId = new Map<string, CommittedTx>();
  const committed: CommittedTx[] = [];
  const commit = (p: TxCommitParams, n: number): CommittedTx => {
    const txId = (p.tx as { txId: string }).txId;
    let rec = byId.get(txId);
    if (rec === undefined && !(lose === "before" && n === 1)) {
      rec = record(++head, txId);
      byId.set(txId, rec);
      committed.push(rec);
    }
    if (n === 1) throw new Error(`socket closed ${lose} the commit`);
    return rec!;
  };
  return { commit, committed };
}

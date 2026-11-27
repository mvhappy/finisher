// The client-path run's `pending` step, page side (#321, arch D50 plan Task 5): a `PendingQueue`
// on the run's own session, and a hold on what the server sends back. `client-path.ts` routes the
// session's `ops.subscribe` through `holdable` and lends this module the run's parts; the spec
// (`specs/client-path.spec.ts`) asserts what it reports. Test tooling, never shipped.
//
// The hold covers both ways an edit could reach the page other than by prediction: the commit's
// **record on the stream** (the page stops pulling `ops.subscribe` items, which the wire client
// then holds) and the `tx.commit` **reply** (awaited, then held). While held, a changed frame
// can only be the core's speculative one. A second edit made while the first is out stays queued
// behind it, and another writer's record that lands in between is one the core rebases it over.
import type { CommittedTx } from "@finisher/core-types";
import type { WireClient } from "./rpc/ws-client.ts";
import { PendingQueue, type PendingHandle, type PendingNotice } from "./session/pending.ts";
import type { PreviewSession } from "./session/snapshot.ts";

/** What the step reads of the run's wasm session (`client-path.ts`'s `WasmSession` has it). */
export interface PendingSession extends PendingHandle {
  frameHash(timeline: string, t: string): string;
  stateHash(): string;
  speculativeHash(): string;
}

/** The run's parts the step uses. */
export interface PendingRun {
  readonly client: WireClient;
  readonly session: PreviewSession<PendingSession>;
  readonly projectId: string;
  readonly timeline: string;
  readonly schemaVersion: number;
}

export interface PendingState {
  /** The session's committed rev (no record applied while held). */
  readonly rev: number;
  /** The plan hash at the asked time: the speculative state's. */
  readonly frameHash: string;
  readonly stateHash: string;
  readonly speculativeHash: string;
  readonly rows: ReadonlyArray<{ readonly txId: string; readonly state: string }>;
  /** `tx.commit` replies that arrived from the server (held or not). */
  readonly replies: number;
  /** Stream records held back by the page so far. */
  readonly heldRecords: number;
}

export interface PendingEditReport extends PendingState {
  readonly txId: string;
  readonly bindings: Readonly<Record<string, string>>;
}

export interface PendingDone extends PendingState {
  /** The first edit's settlement. */
  readonly settled: { readonly rev: number; readonly bindings: Readonly<Record<string, string>> };
  /** Every edit's, in the order they were made. */
  readonly all: ReadonlyArray<{ readonly txId: string; readonly rev: number }>;
  readonly notices: readonly PendingNotice[];
}

export interface PendingPage {
  /** Holds the stream's records and the commit replies until `pendingRelease`. */
  pendingHold(): Promise<void>;
  /** The session's state now: its rev and the plan hash at `t`. */
  pendingState(t: string): Promise<PendingState>;
  /** Proposes `ops` through the run's queue (made on first use). */
  pendingEdit(ops: readonly unknown[], t: string): Promise<PendingEditReport>;
  /** Releases the records, then the replies; resolves once every edit settled. */
  pendingRelease(t: string): Promise<PendingDone>;
}

interface Gate {
  promise: Promise<void>;
  release(): void;
}
const gate = (): Gate => {
  let release!: () => void;
  const promise = new Promise<void>((r) => (release = r));
  return { promise, release };
};

let records: Gate | undefined;
let replies: Gate | undefined;
let heldRecords = 0;
let replyCount = 0;
let queue: PendingQueue<PendingSession> | undefined;
type Settled = { rev: number; bindings: Readonly<Record<string, string>> };
/** Each edit's settlement, in the order they were made. */
const settled: Array<{ txId: string; settled: Promise<Settled> }> = [];
const notices: PendingNotice[] = [];

/** `items` with each one held while the page holds records. */
export async function* holdable(items: AsyncIterable<CommittedTx>): AsyncGenerator<CommittedTx> {
  for await (const item of items) {
    if (records !== undefined) {
      heldRecords++;
      await records.promise;
    }
    yield item;
  }
}

function queueOf(run: PendingRun): PendingQueue<PendingSession> {
  if (queue !== undefined) return queue;
  const rpc = {
    txGet: (p: Parameters<WireClient["txGet"]>[0]) => run.client.txGet(p),
    txCommit: async (p: Parameters<WireClient["txCommit"]>[0]) => {
      const ack = await run.client.txCommit(p);
      replyCount++;
      if (replies !== undefined) await replies.promise;
      return ack;
    },
  };
  queue = PendingQueue.attach({ session: run.session, rpc, projectId: run.projectId, branch: "main", author: "client-path", schemaVersion: run.schemaVersion });
  queue.on((n) => notices.push(n));
  return queue;
}

function stateOf(run: PendingRun, t: string): PendingState {
  const h = run.session.current();
  return {
    rev: h.rev,
    frameHash: h.frameHash(run.timeline, t),
    stateHash: h.stateHash(),
    speculativeHash: h.speculativeHash(),
    rows: queue?.rows() ?? [],
    replies: replyCount,
    heldRecords,
  };
}

/** The run as `client-path.ts` keeps it (its fields fill in as the steps run). */
interface RunLike {
  readonly client: WireClient;
  readonly session?: unknown;
  readonly projectId?: string;
  readonly timeline?: string;
  readonly schemaVersion?: number;
}

function partsOf(r: RunLike | undefined): PendingRun {
  if (r?.session === undefined || r.projectId === undefined || r.timeline === undefined || r.schemaVersion === undefined) {
    throw new Error("the pending step needs the run's session: run the earlier steps first");
  }
  // The run's wasm session is the shipped `Session`, which has the pending surface.
  const session = r.session as PreviewSession<PendingSession>;
  return { client: r.client, session, projectId: r.projectId, timeline: r.timeline, schemaVersion: r.schemaVersion };
}

/** The step's page functions over the run `run()` gives (read afresh on each call). */
export function pendingPage(run: () => RunLike | undefined): PendingPage {
  const of = (): PendingRun => partsOf(run());
  return {
    pendingHold: async () => {
      records ??= gate();
      replies ??= gate();
    },
    pendingState: async (t) => stateOf(of(), t),
    pendingEdit: async (ops, t) => {
      const run = of();
      const p = queueOf(run).propose(ops);
      settled.push({ txId: p.txId, settled: p.settled });
      return { txId: p.txId, bindings: p.bindings, ...stateOf(run, t) };
    },
    pendingRelease: async (t) => {
      const run = of();
      const r = records;
      const a = replies;
      records = undefined;
      replies = undefined;
      if (settled.length === 0) throw new Error("no pending edit was made");
      // The records first: the own one settles the first edit before its reply is let through,
      // and another writer's rebases a queued one; the reply then frees the slot for that one.
      r?.release();
      const first = await settled[0]!.settled;
      a?.release();
      const all = await Promise.all(settled.map(async (s) => ({ txId: s.txId, rev: (await s.settled).rev })));
      await new Promise((ok) => setTimeout(ok, 0));
      return { settled: first, all, notices: [...notices], ...stateOf(run, t) };
    },
  };
}

/** Ends the step's queue (the run's close). */
export function pendingClose(): void {
  queue?.close();
  queue = undefined;
  settled.length = 0;
  records?.release();
  replies?.release();
  records = undefined;
  replies = undefined;
  heldRecords = 0;
  replyCount = 0;
  notices.length = 0;
}

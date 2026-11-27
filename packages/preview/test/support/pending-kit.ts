// Shared by the pending-queue suites: a `PreviewSession` on `FakeRpc` with a `PendingQueue` over
// `FakePendingSession`s, and small promise helpers.
import { expect, vi } from "vitest";
import { PendingQueue, type PendingNotice } from "../../src/session/pending.ts";
import type { FinErrorLike, TxCommitParams } from "../../src/session/rpc.ts";
import { PreviewSession, type SessionEvent } from "../../src/session/snapshot.ts";
import { type FakePendingSession, type FakeRpc, fakePendingFactory, gen } from "./fake-rpc.ts";

export const snap = (project: string, rev: number, n = 0) => ({ project, rev, generation: gen(n) });

/** A promise and its settlers. */
export function deferred<T>(): { promise: Promise<T>; resolve(v: T): void; reject(e: unknown): void } {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((res, rej) => ((resolve = res), (reject = rej)));
  return { promise, resolve, reject };
}

/** Lets every queued microtask and the fakes' immediate sleeps run. */
export const settle = async (): Promise<void> => {
  for (let i = 0; i < 20; i++) await new Promise((r) => setTimeout(r, 0));
};

export function open(rpc: FakeRpc, o: { reportError?: (e: unknown) => void; sleep?: (ms: number, signal?: AbortSignal) => Promise<void> } = {}) {
  const f = fakePendingFactory();
  const events: SessionEvent[] = [];
  const session = PreviewSession.start({ rpc, projectId: "p1", branch: "main", fromSnapshot: f.fromSnapshot, sleep: async () => {} });
  session.on((e) => events.push(e));
  let n = 0;
  const queue = PendingQueue.attach({
    session,
    rpc,
    projectId: "p1",
    branch: "main",
    author: "me",
    schemaVersion: 9,
    newTxId: () => `t${++n}`,
    sleep: o.sleep ?? (async () => {}),
    ...(o.reportError === undefined ? {} : { reportError: o.reportError }),
  });
  const notices: PendingNotice[] = [];
  queue.on((e) => notices.push(e));
  const handle = (i = 0): FakePendingSession => f.sessions[i]!;
  return { session, queue, f, events, notices, handle };
}

/** A tracked `settled`: what it settled with, once. */
export function watch(p: Promise<{ rev: number; bindings: Record<string, string> }>) {
  const out: { value?: { rev: number; bindings: Record<string, string> }; error?: FinErrorLike; times: number } = { times: 0 };
  p.then(
    (v) => ((out.value = v), out.times++),
    (e: FinErrorLike) => ((out.error = e), out.times++),
  );
  return out;
}

export const ids = (calls: TxCommitParams[]) => calls.map((c) => (c.tx as { txId: string }).txId);

export async function started(rpc: FakeRpc) {
  const o = open(rpc);
  await o.session.ready;
  await vi.waitFor(() => expect(rpc.streams).toHaveLength(1));
  return o;
}

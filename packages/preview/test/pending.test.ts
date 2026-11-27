// `PendingQueue` (#321, arch D50, plan Task 5): the client's queue over the wasm core's pending
// transactions. One `tx.commit` in flight; a tx settles when its record arrives on the stream; a
// lost reply resends the frozen form; a lost stream keeps the handle while anything is pending;
// a forced re-snapshot drops the queued edits and carries the sent one. With `FakeRpc` and a
// scripted pending core (`FakePendingSession`).
import { readFileSync } from "node:fs";
import type { CommittedTx } from "@finisher/core-types";
import { isKnownCode } from "@finisher/contracts/errors";
import { describe, expect, it, vi } from "vitest";
import { PendingQueue, type PendingNotice } from "../src/session/pending.ts";
import type { FinErrorLike, TxCommitParams } from "../src/session/rpc.ts";
import { PreviewSession, type SessionEvent } from "../src/session/snapshot.ts";
import { FakePendingSession, FakeRpc, fakePendingFactory, finErr, gen, record } from "./support/fake-rpc.ts";

const snap = (project: string, rev: number, n = 0) => ({ project, rev, generation: gen(n) });

/** A promise and its settlers. */
function deferred<T>(): { promise: Promise<T>; resolve(v: T): void; reject(e: unknown): void } {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((res, rej) => ((resolve = res), (reject = rej)));
  return { promise, resolve, reject };
}

/** Lets every queued microtask and the fakes' immediate sleeps run. */
const settle = async (): Promise<void> => {
  for (let i = 0; i < 20; i++) await new Promise((r) => setTimeout(r, 0));
};

function open(rpc: FakeRpc, o: { reportError?: (e: unknown) => void; sleep?: (ms: number) => Promise<void> } = {}) {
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
function watch(p: Promise<{ rev: number; bindings: Record<string, string> }>) {
  const out: { value?: { rev: number; bindings: Record<string, string> }; error?: FinErrorLike; times: number } = { times: 0 };
  p.then(
    (v) => ((out.value = v), out.times++),
    (e: FinErrorLike) => ((out.error = e), out.times++),
  );
  return out;
}

const ids = (calls: TxCommitParams[]) => calls.map((c) => (c.tx as { txId: string }).txId);

async function started(rpc: FakeRpc) {
  const o = open(rpc);
  await o.session.ready;
  await vi.waitFor(() => expect(rpc.streams).toHaveLength(1));
  return o;
}

describe("PendingQueue", () => {
  it("one_in_flight", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3)];
    const answer = deferred<CommittedTx>();
    rpc.commit = (_p, n) => (n === 1 ? answer.promise : record(5, "t2"));
    const { queue, session } = await started(rpc);
    queue.propose([{ op: "item.trim" }]);
    queue.propose([{ op: "item.move" }]);
    await settle();
    expect(ids(rpc.commitCalls)).toEqual(["t1"]);
    answer.resolve(record(4, "t1"));
    await settle();
    // Acknowledged, not yet resolved: the next waits for the record.
    expect(ids(rpc.commitCalls)).toEqual(["t1"]);
    rpc.streams[0]!.pushRecord(record(4, "t1"));
    await vi.waitFor(() => expect(ids(rpc.commitCalls)).toEqual(["t1", "t2"]));
    expect(session.current().rev).toBe(4);
    await session.close();
  });

  it("settles_on_stream_not_on_answer", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3)];
    rpc.commit = () => record(4, "t1", { $c: "c9" });
    const { queue, session, notices } = await started(rpc);
    const p = queue.propose([{ op: "item.insert", id: "$c" }]);
    expect(p.txId).toBe("t1");
    expect(p.bindings).toEqual({ $c: "spec-t1" });
    const s = watch(p.settled);
    await settle();
    expect(rpc.commitCalls).toHaveLength(1);
    expect(s.times).toBe(0);
    rpc.streams[0]!.pushRecord(record(4, "t1", { $c: "c9" }));
    await vi.waitFor(() => expect(s.times).toBe(1));
    expect(s.value).toEqual({ rev: 4, bindings: { $c: "c9" } });
    expect(notices).toContainEqual({ type: "resolved", txId: "t1", rev: 4, bindings: { $c: "c9" } });
    expect(queue.rows()).toEqual([]);
    await session.close();
  });

  it("refusal_rejects_and_sends_next", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3)];
    const conflict = finErr("CONFLICT", { reason: "itemMissing" });
    rpc.commit = (_p, n) => {
      if (n === 1) throw conflict;
      return new Promise<never>(() => {});
    };
    const { queue, session, notices, handle } = await started(rpc);
    const a = watch(queue.propose([{ op: "item.trim" }]).settled);
    queue.propose([{ op: "item.move" }]);
    await vi.waitFor(() => expect(ids(rpc.commitCalls)).toEqual(["t1", "t2"]));
    expect(a.error).toMatchObject({ code: "CONFLICT" });
    expect(handle().rejected.map((r) => r.txId)).toEqual(["t1"]);
    // The owner's rule: a refused pending edit reverts, with a notice.
    expect(notices).toContainEqual(expect.objectContaining({ type: "dropped", txId: "t1", error: expect.objectContaining({ code: "CONFLICT" }) }));
    await session.close();
  });

  it("transport_error_resends_same_tx_id", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3)];
    rpc.commit = (_p, n) => {
      if (n === 1) throw new Error("socket closed");
      return record(4, "t1");
    };
    const { queue, session } = await started(rpc);
    const s = watch(queue.propose([{ op: "item.trim" }]).settled);
    await vi.waitFor(() => expect(rpc.commitCalls).toHaveLength(2));
    // The same frozen form: txId, ops, baseRev and generation.
    expect(rpc.commitCalls[1]).toEqual(rpc.commitCalls[0]);
    expect(rpc.commitCalls[0]).toMatchObject({ projectId: "p1", generation: gen(0), tx: { txId: "t1", baseRev: 3 } });
    expect(s.times).toBe(0);
    rpc.streams[0]!.pushRecord(record(4, "t1"));
    await vi.waitFor(() => expect(s.value).toEqual({ rev: 4, bindings: {} }));
    await session.close();
  });

  it("resnapshot_resolves_acknowledged", async () => {
    const rpc = new FakeRpc();
    // The re-read snapshot already holds the own commit (rev 4).
    rpc.snapshots = [snap("A", 3), snap("B", 4)];
    rpc.commit = () => record(4, "t1", { $c: "c9" });
    const { queue, session, f } = await started(rpc);
    const s = watch(queue.propose([{ op: "item.insert", id: "$c" }]).settled);
    await vi.waitFor(() => expect(rpc.commitCalls).toHaveLength(1));
    await settle();
    // A replay failure: the handle cannot follow, a new snapshot is taken.
    rpc.streams[0]!.fail(finErr("REPLAY_FAILED"));
    await vi.waitFor(() => expect(f.sessions).toHaveLength(2));
    // Its acknowledgement is at or below the new snapshot's rev on the same generation.
    await vi.waitFor(() => expect(s.value).toEqual({ rev: 4, bindings: { $c: "c9" } }));
    expect(rpc.commitCalls).toHaveLength(1);
    await session.close();
  });

  it("lost_stream_resubscribes_and_rebases_queue", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3, 2)];
    rpc.commit = () => new Promise<never>(() => {});
    const { queue, session, f, notices } = await started(rpc);
    queue.propose([{ op: "item.trim" }]);
    queue.propose([{ op: "item.move" }]);
    await vi.waitFor(() => expect(rpc.commitCalls).toHaveLength(1));
    rpc.streams[0]!.end();
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(2));
    // No new snapshot: the same handle subscribes again from its rev and generation.
    expect(rpc.snapshotCalls).toHaveLength(1);
    expect(rpc.streams[1]!.params).toEqual({ projectId: "p1", branch: "main", fromRev: 3, generation: gen(2) });
    rpc.streams[1]!.push(4);
    await vi.waitFor(() => expect(f.sessions[0]!.rev).toBe(4));
    expect(f.sessions).toHaveLength(1);
    expect(notices).toContainEqual({ type: "rebased", txId: "t2" });
    expect(queue.rows().map((r) => r.txId)).toEqual(["t1", "t2"]);
    await session.close();
  });

  it("forced_resnapshot_drops_queued", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3), snap("B", 3)];
    const answer = deferred<CommittedTx>();
    rpc.commit = () => answer.promise;
    const { queue, session, f, notices } = await started(rpc);
    const a = watch(queue.propose([{ op: "item.trim" }]).settled);
    const b = watch(queue.propose([{ op: "item.move" }]).settled);
    await vi.waitFor(() => expect(rpc.commitCalls).toHaveLength(1));
    rpc.streams[0]!.fail(finErr("REPLAY_FAILED"));
    await vi.waitFor(() => expect(b.times).toBe(1));
    expect(b.error).toMatchObject({ code: "PENDING_DROPPED", details: { reason: "resync", cause: "REPLAY_FAILED" } });
    expect(notices).toContainEqual(expect.objectContaining({ type: "dropped", txId: "t2" }));
    // Never re-proposed unmapped on the new handle; the sent one is carried, not dropped.
    expect(f.sessions[1]!.proposed).toEqual([]);
    expect(a.times).toBe(0);
    expect(queue.rows()).toEqual([{ txId: "t1", state: "carried" }]);
    // Its answer is past the new snapshot's rev: its record settles it.
    answer.resolve(record(4, "t1"));
    await settle();
    expect(a.times).toBe(0);
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(2));
    rpc.streams[1]!.pushRecord(record(4, "t1", { $c: "c1" }));
    await vi.waitFor(() => expect(a.value).toEqual({ rev: 4, bindings: { $c: "c1" } }));
    await session.close();
  });

  it("rewind_drops_queued", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3, 0), snap("B", 3, 1)];
    rpc.commit = () => new Promise<never>(() => {});
    const { queue, session } = await started(rpc);
    queue.propose([{ op: "item.trim" }]);
    const b = watch(queue.propose([{ op: "item.move" }]).settled);
    await vi.waitFor(() => expect(rpc.commitCalls).toHaveLength(1));
    rpc.streams[0]!.fail(finErr("HISTORY_REWOUND", { branch: "main", rev: 3 }));
    await vi.waitFor(() => expect(b.times).toBe(1));
    expect(b.error).toMatchObject({ code: "PENDING_DROPPED", details: { reason: "historyChanged", cause: "HISTORY_REWOUND" } });
    await session.close();
  });

  it("listener_error_does_not_stop_queue", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3)];
    rpc.commit = (_p, n) => {
      if (n === 1) throw finErr("CONFLICT");
      return new Promise<never>(() => {});
    };
    const reported: unknown[] = [];
    const o = open(rpc, { reportError: (e) => reported.push(e) });
    await o.session.ready;
    o.queue.on(() => {
      throw new Error("a listener broke");
    });
    o.queue.propose([{ op: "item.trim" }]).settled.catch(() => {});
    o.queue.propose([{ op: "item.move" }]);
    await vi.waitFor(() => expect(ids(rpc.commitCalls)).toEqual(["t1", "t2"]));
    expect(reported).toContainEqual(new Error("a listener broke"));
    await o.session.close();
  });

  it("record_before_answer", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3)];
    const answer = deferred<CommittedTx>();
    rpc.commit = (_p, n) => (n === 1 ? answer.promise : new Promise<never>(() => {}));
    const { queue, session, notices } = await started(rpc);
    const s = watch(queue.propose([{ op: "item.trim" }]).settled);
    queue.propose([{ op: "item.move" }]);
    await vi.waitFor(() => expect(rpc.commitCalls).toHaveLength(1));
    rpc.streams[0]!.pushRecord(record(4, "t1"));
    await vi.waitFor(() => expect(s.times).toBe(1));
    // Still one in flight: the next goes once the answer is in.
    await settle();
    expect(rpc.commitCalls).toHaveLength(1);
    answer.resolve(record(4, "t1"));
    await vi.waitFor(() => expect(rpc.commitCalls).toHaveLength(2));
    expect(s).toMatchObject({ value: { rev: 4 }, times: 1 });
    expect(notices.filter((n) => n.type === "resolved")).toHaveLength(1);
    await session.close();
  });

  it("answer_before_record", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3)];
    rpc.commit = () => record(4, "t1");
    const { queue, session, notices } = await started(rpc);
    const s = watch(queue.propose([{ op: "item.trim" }]).settled);
    await vi.waitFor(() => expect(rpc.commitCalls).toHaveLength(1));
    await settle();
    expect(s.times).toBe(0);
    rpc.streams[0]!.pushRecord(record(4, "t1"));
    await vi.waitFor(() => expect(s.times).toBe(1));
    await settle();
    expect(s).toMatchObject({ value: { rev: 4 }, times: 1 });
    expect(notices.filter((n) => n.type === "resolved")).toHaveLength(1);
    await session.close();
  });

  it("reply_lost_before_commit_resends_and_commits_once", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3)];
    // The first call never reached the server; the second commits.
    rpc.commit = (_p, n) => {
      if (n === 1) throw new Error("socket closed before the request was written");
      return record(4, "t1");
    };
    const { queue, session, handle } = await started(rpc);
    const s = watch(queue.propose([{ op: "item.trim" }]).settled);
    await vi.waitFor(() => expect(rpc.commitCalls).toHaveLength(2));
    rpc.streams[0]!.pushRecord(record(4, "t1"));
    await vi.waitFor(() => expect(s.times).toBe(1));
    await settle();
    expect(rpc.commitCalls).toHaveLength(2);
    expect(handle().applied).toEqual([4]);
    await session.close();
  });

  it("reply_lost_after_commit_resend_answers_same_record", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3)];
    // The first call committed but its reply was lost; the resend answers the same record.
    rpc.commit = (_p, n) => {
      if (n === 1) throw new Error("socket closed after the request was written");
      return { ...record(4, "t1"), deduped: true } as unknown as CommittedTx;
    };
    const { queue, session } = await started(rpc);
    const s = watch(queue.propose([{ op: "item.trim" }]).settled);
    await vi.waitFor(() => expect(rpc.commitCalls).toHaveLength(2));
    expect(rpc.commitCalls[1]).toEqual(rpc.commitCalls[0]);
    rpc.streams[0]!.pushRecord(record(4, "t1"));
    await vi.waitFor(() => expect(s).toMatchObject({ value: { rev: 4 }, times: 1 }));
    await session.close();
  });

  it("own_record_after_failed_prediction_settles", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3)];
    rpc.commit = () => new Promise<never>(() => {});
    const { queue, session, handle } = await started(rpc);
    const s = watch(queue.propose([{ op: "item.trim" }]).settled);
    await vi.waitFor(() => expect(rpc.commitCalls).toHaveLength(1));
    handle().unpredictOn.add("t1");
    rpc.streams[0]!.push(4);
    await vi.waitFor(() => expect(queue.rows()).toEqual([{ txId: "t1", state: "sentUnpredicted" }]));
    // A failed prediction never settles a sent tx: the server may still commit it.
    await settle();
    expect(s.times).toBe(0);
    rpc.streams[0]!.pushRecord(record(5, "t1"));
    await vi.waitFor(() => expect(s.value).toEqual({ rev: 5, bindings: {} }));
    await session.close();
  });

  it("same_generation_ripple_is_mapped_not_retargeted", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3)];
    rpc.commit = () => new Promise<never>(() => {});
    const { queue, session, handle, notices } = await started(rpc);
    queue.propose([{ op: "item.trim" }]);
    const b = watch(queue.propose([{ op: "item.move" }]).settled);
    await vi.waitFor(() => expect(rpc.commitCalls).toHaveLength(1));
    rpc.streams[0]!.fail(new Error("socket closed"));
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(2));
    // Another writer's ripple arrives on the reopened stream: the core maps the queued edit.
    rpc.streams[1]!.push(4);
    await vi.waitFor(() => expect(notices).toContainEqual({ type: "rebased", txId: "t2" }));
    expect(handle().proposed).toHaveLength(2);
    expect(handle().withdrawn).toEqual([]);
    expect(b.times).toBe(0);
    await session.close();
  });

  it("changed_generation_lost_ack_rejects", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3, 0), snap("B", 4, 1)];
    const lost = deferred<CommittedTx>();
    rpc.commit = (_p, n) => (n === 1 ? lost.promise : record(4, "t1"));
    const { queue, session, f } = await started(rpc);
    const s = watch(queue.propose([{ op: "item.trim" }]).settled);
    await vi.waitFor(() => expect(rpc.commitCalls).toHaveLength(1));
    rpc.streams[0]!.fail(finErr("HISTORY_REWOUND", { branch: "main", rev: 3 }));
    await vi.waitFor(() => expect(f.sessions).toHaveLength(2));
    lost.reject(new Error("socket closed"));
    // Resent with its frozen form (the old generation); an answer of the old history settles nothing.
    await vi.waitFor(() => expect(s.times).toBe(1));
    expect(rpc.commitCalls[1]).toEqual(rpc.commitCalls[0]);
    // The history it was committed in is gone: the store's own refusal of such a commit.
    expect(s.error).toMatchObject({ code: "HISTORY_REWOUND", details: { branch: "main", rev: 4, reason: "GENERATION", generation: 1, expected: 0 } });
    await session.close();
  });

  it("partial_mid_queue_drops_queued_keeps_applying", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3)];
    rpc.commit = () => new Promise<never>(() => {});
    const { queue, session, handle } = await started(rpc);
    const a = watch(queue.propose([{ op: "item.trim" }]).settled);
    const b = watch(queue.propose([{ op: "item.move" }]).settled);
    const c = watch(queue.propose([{ op: "marker.add" }]).settled);
    await vi.waitFor(() => expect(rpc.commitCalls).toHaveLength(1));
    const newer = finErr("NEWER_FORMAT", { kind: "branch", class: "additive", sinceRev: 4, schemaVersion: 10, supported: 9 });
    handle().notWritable = newer;
    rpc.streams[0]!.push(4);
    await vi.waitFor(() => expect(c.times).toBe(1));
    expect(b.error).toEqual(newer);
    expect(c.error).toEqual(newer);
    expect(handle().withdrawn).toEqual(["t2", "t3"]);
    expect(a.times).toBe(0);
    rpc.streams[0]!.push(5);
    rpc.streams[0]!.pushRecord(record(6, "t1"));
    await vi.waitFor(() => expect(a.value).toEqual({ rev: 6, bindings: {} }));
    expect(handle().applied).toEqual([4, 5, 6]);
    await session.close();
  });

  it("transport_codes_resend_others_refuse", async () => {
    const outcome = async (error: unknown): Promise<"resent" | "refused"> => {
      const rpc = new FakeRpc();
      rpc.snapshots = [snap("A", 3)];
      rpc.commit = (_p, n) => {
        if (n === 1) throw error;
        return new Promise<never>(() => {});
      };
      const { queue, session } = await started(rpc);
      const s = watch(queue.propose([{ op: "item.trim" }]).settled);
      await vi.waitFor(() => expect(rpc.commitCalls.length === 2 || s.times === 1).toBe(true));
      await session.close();
      return s.times === 1 ? "refused" : "resent";
    };
    const withClass = (code: string, cls: string): FinErrorLike => ({ ...finErr(code), class: cls });
    for (const e of [new Error("socket closed"), finErr("SERVER_TIMEOUT"), finErr("ENGINE_CLOSED"), finErr("ENGINE_BUSY"), withClass("A_NEWER_SERVERS_CODE", "unavailable")]) {
      expect(await outcome(e), JSON.stringify(e)).toBe("resent");
    }
    // A known code keeps its own rule whatever class it carries; an unknown one needs `unavailable`.
    for (const e of [finErr("CONFLICT"), withClass("PROJECT_NOT_FOUND", "unavailable"), withClass("A_NEWER_SERVERS_CODE", "conflict")]) {
      expect(await outcome(e), JSON.stringify(e)).toBe("refused");
    }
  });

  it("reopen_resends_at_once", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3)];
    rpc.commit = (_p, n) => {
      if (n === 1) throw new Error("socket closed");
      return new Promise<never>(() => {});
    };
    // The backoff never ends here: only the reopened stream can send it again.
    const o = open(rpc, { sleep: () => new Promise<never>(() => {}) });
    await o.session.ready;
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(1));
    o.queue.propose([{ op: "item.trim" }]);
    await settle();
    expect(rpc.commitCalls).toHaveLength(1);
    rpc.streams[0]!.fail(new Error("socket closed"));
    await vi.waitFor(() => expect(rpc.commitCalls).toHaveLength(2));
    expect(rpc.streams).toHaveLength(2);
    expect(rpc.commitCalls[1]).toEqual(rpc.commitCalls[0]);
    await o.session.close();
  });

  it("carried_holds_new_edits_behind_it", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3), snap("B", 3)];
    const answer = deferred<CommittedTx>();
    rpc.commit = (_p, n) => (n === 1 ? answer.promise : new Promise<never>(() => {}));
    const { queue, session, f } = await started(rpc);
    queue.propose([{ op: "item.trim" }]);
    await vi.waitFor(() => expect(rpc.commitCalls).toHaveLength(1));
    rpc.streams[0]!.fail(finErr("REPLAY_FAILED"));
    await vi.waitFor(() => expect(f.sessions).toHaveLength(2));
    const c = watch(queue.propose([{ op: "marker.add" }]).settled);
    answer.resolve(record(4, "t1"));
    await settle();
    // The carried one keeps the slot: the new edit is queued on the new handle, not sent.
    expect(ids(rpc.commitCalls)).toEqual(["t1"]);
    expect(queue.rows()).toEqual([
      { txId: "t1", state: "carried" },
      { txId: "t2", state: "queued" },
    ]);
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(2));
    rpc.streams[1]!.pushRecord(record(4, "t1"));
    await vi.waitFor(() => expect(ids(rpc.commitCalls)).toEqual(["t1", "t2"]));
    expect(c.times).toBe(0);
    await session.close();
  });

  it("unknown_event_type_is_skipped", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3)];
    rpc.commit = () => new Promise<never>(() => {});
    const { queue, session, handle, notices } = await started(rpc);
    queue.propose([{ op: "item.trim" }]);
    handle().extra = [{ type: "promoted", txId: "t1", future: true }];
    rpc.streams[0]!.push(4);
    await vi.waitFor(() => expect(handle().rev).toBe(4));
    await settle();
    expect(notices.map((n) => n.type)).toEqual(["rebased"]);
    expect(queue.rows().map((r) => r.txId)).toEqual(["t1"]);
    await session.close();
  });

  it("refused_propose_queues_nothing", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3)];
    const { queue, session } = await started(rpc);
    expect(() => queue.propose([{ op: "item.trim", id: "$bad" }])).toThrow(expect.objectContaining({ code: "NOT_FOUND" }));
    await settle();
    expect(rpc.commitCalls).toEqual([]);
    expect(queue.rows()).toEqual([]);
    await session.close();
  });

  it("edits_and_drags_redraw_not_send", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3), snap("B", 3)];
    rpc.commit = () => new Promise<never>(() => {});
    const { queue, session, events, f } = await started(rpc);
    const before = events.length;
    queue.setTransient("self", [{ op: "item.move", item: "i1", at: "1" }]);
    expect(f.sessions[0]!.transients.get("self")).toBe(JSON.stringify([{ op: "item.move", item: "i1", at: "1" }]));
    queue.propose([{ op: "item.trim" }]);
    // Each changes the drawn state without a record: the player hears it as a new state.
    expect(events.slice(before)).toEqual([
      { type: "speculative", epoch: 1 },
      { type: "speculative", epoch: 1 },
    ]);
    await settle();
    expect(rpc.commitCalls).toHaveLength(1);
    // A drag in progress is drawn on the next handle too; a cleared one is gone.
    rpc.streams[0]!.fail(finErr("REPLAY_FAILED"));
    await vi.waitFor(() => expect(f.sessions).toHaveLength(2));
    expect(f.sessions[1]!.transients.get("self")).toBeDefined();
    queue.clearTransient("self");
    expect(f.sessions[1]!.transients.size).toBe(0);
    await session.close();
  });
});

describe("the codes the queue acts on", () => {
  it("are catalogue codes", () => {
    const src = readFileSync(new URL("../src/session/pending.ts", import.meta.url), "utf8");
    const codes = new Set([...src.matchAll(/(?:finError\(|TRANSPORT = new Set\(\[[^\]]*?)"([A-Z][A-Z0-9_]+)"/g)].map((m) => m[1]!));
    const transport = /const TRANSPORT = new Set\(\[([^\]]*)\]\)/.exec(src)?.[1] ?? "";
    for (const m of transport.matchAll(/"([A-Z][A-Z0-9_]+)"/g)) codes.add(m[1]!);
    expect([...codes]).toEqual(expect.arrayContaining(["PENDING_DROPPED", "HISTORY_REWOUND", "PREVIEW_SESSION_CLOSED", "ENGINE_BUSY"]));
    for (const code of codes) expect(isKnownCode(code), code).toBe(true);
  });
});

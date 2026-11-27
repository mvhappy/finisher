// `PendingQueue` (#321, arch D50, plan Task 5) across the session's life: edits made while the
// session reads again after a lost stream, the session's and the queue's close, final refusals,
// withdrawals, and the carried tx's other answers. With `FakeRpc` and `FakePendingSession`.
import type { CommittedTx } from "@finisher/core-types";
import { describe, expect, it, vi } from "vitest";
import type { SnapshotGetResult } from "../src/session/rpc.ts";
import { FakeRpc, finErr, gen, record } from "./support/fake-rpc.ts";
import { deferred, ids, open, settle, snap, started, watch } from "./support/pending-kit.ts";

/** What the player and the editor hear, in order: session events and queue notices. */
function heard(o: ReturnType<typeof open>): string[] {
  const log: string[] = [];
  o.session.on((e) => log.push(`session:${e.type}`));
  o.queue.on((n) => log.push(`${n.type}:${n.txId}`));
  return log;
}

describe("PendingQueue across the session's life", () => {
  it("edits_while_reading_again_keep_the_handle", async () => {
    const rpc = new FakeRpc();
    const gate = deferred<SnapshotGetResult>();
    rpc.snapshots = [snap("A", 3), () => gate.promise];
    rpc.commit = () => new Promise<never>(() => {});
    const { queue, session, f, notices } = await started(rpc);
    // Nothing pending when the stream ends: the session goes for a new snapshot.
    rpc.streams[0]!.end();
    await vi.waitFor(() => expect(rpc.snapshotCalls).toHaveLength(2));
    const a = watch(queue.propose([{ op: "item.trim" }]).settled);
    const b = watch(queue.propose([{ op: "item.move" }]).settled);
    gate.resolve(snap("A", 3) as SnapshotGetResult);
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(2));
    await settle();
    // The edits hold the handle: the snapshot read meanwhile is set aside, the handle subscribes again.
    expect(f.sessions).toHaveLength(1);
    expect(rpc.streams[1]!.params).toEqual({ projectId: "p1", branch: "main", fromRev: 3, generation: gen(0) });
    expect(notices.filter((n) => n.type === "dropped")).toEqual([]);
    expect([a.times, b.times]).toEqual([0, 0]);
    expect(queue.rows().map((r) => r.txId)).toEqual(["t1", "t2"]);
    await session.close();
  });

  it("offline_edits_survive_the_reconnect", async () => {
    const rpc = new FakeRpc();
    const gate = deferred<SnapshotGetResult>();
    rpc.snapshots = [snap("A", 3), () => gate.promise, snap("B", 3)];
    rpc.commit = () => new Promise<never>(() => {});
    const { queue, session, f, notices } = await started(rpc);
    rpc.streams[0]!.fail(new Error("socket closed"));
    await vi.waitFor(() => expect(rpc.snapshotCalls).toHaveLength(2));
    // Offline: edits pile up while the snapshot cannot be read.
    queue.propose([{ op: "item.trim" }]);
    queue.propose([{ op: "item.move" }]);
    gate.reject(new Error("socket closed"));
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(2));
    await settle();
    // Back online: the kept handle subscribes again; nothing is dropped.
    expect(rpc.snapshotCalls).toHaveLength(2);
    expect(f.sessions).toHaveLength(1);
    expect(rpc.streams[1]!.params).toMatchObject({ fromRev: 3, generation: gen(0) });
    expect(notices.filter((n) => n.type === "dropped")).toEqual([]);
    expect(queue.rows().map((r) => r.txId)).toEqual(["t1", "t2"]);
    await session.close();
  });

  it("session_close_settles_the_queue_and_stops_resending", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3)];
    rpc.commit = () => {
      throw new Error("socket closed");
    };
    const o = open(rpc, { sleep: (ms) => new Promise<void>((r) => setTimeout(r, Math.min(ms, 5))) });
    await o.session.ready;
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(1));
    const s = watch(o.queue.propose([{ op: "item.trim" }]).settled);
    await vi.waitFor(() => expect(rpc.commitCalls.length).toBeGreaterThan(1));
    await o.session.close();
    await vi.waitFor(() => expect(s.times).toBe(1));
    expect(s.error).toMatchObject({ code: "PREVIEW_SESSION_CLOSED" });
    const sent = rpc.commitCalls.length;
    await new Promise((r) => setTimeout(r, 60));
    expect(rpc.commitCalls).toHaveLength(sent);
    expect(() => o.queue.propose([{ op: "item.move" }])).toThrow(expect.objectContaining({ code: "PREVIEW_SESSION_CLOSED" }));
  });

  it("propose_after_close_throws", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3)];
    const { queue, session, handle } = await started(rpc);
    queue.close();
    expect(() => queue.propose([{ op: "item.trim" }])).toThrow(expect.objectContaining({ code: "PREVIEW_SESSION_CLOSED" }));
    expect(handle().proposed).toEqual([]);
    await session.close();
  });

  it("queue_close_withdraws_queued_and_redraws", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3)];
    rpc.commit = () => new Promise<never>(() => {});
    const o = await started(rpc);
    const a = watch(o.queue.propose([{ op: "item.trim" }]).settled);
    const b = watch(o.queue.propose([{ op: "item.move" }]).settled);
    o.queue.setTransient("self", [{ op: "item.move", item: "i1", at: "1" }]);
    await vi.waitFor(() => expect(rpc.commitCalls).toHaveLength(1));
    const before = o.events.length;
    o.queue.close();
    await settle();
    // The queued edit is no longer drawn; the sent one may still commit, so the core keeps it.
    expect(o.handle().withdrawn).toEqual(["t2"]);
    expect(o.handle().transients.size).toBe(0);
    expect(o.events.slice(before)).toContainEqual({ type: "speculative", epoch: 1 });
    expect(a.error).toMatchObject({ code: "PREVIEW_SESSION_CLOSED" });
    expect(b.error).toMatchObject({ code: "PREVIEW_SESSION_CLOSED" });
    await o.session.close();
  });

  it("close_aborts_the_backoff", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3)];
    rpc.commit = () => {
      throw new Error("socket closed");
    };
    const signals: AbortSignal[] = [];
    const o = open(rpc, { sleep: (_ms, signal) => (signals.push(signal!), new Promise<void>(() => {})) });
    await o.session.ready;
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(1));
    o.queue.propose([{ op: "item.trim" }]);
    await vi.waitFor(() => expect(signals).toHaveLength(1));
    expect(signals[0]!.aborted).toBe(false);
    await o.session.close();
    // No timer of the queue's survives its close.
    expect(signals.every((s) => s.aborted)).toBe(true);
  });

  it("final_refusal_withdraws_queued_then_redraws", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3)];
    const tooOld = finErr("SERVER_TOO_OLD", { serverSchema: 7, clientSchema: 9 });
    const answer = deferred<CommittedTx>();
    rpc.commit = () => answer.promise;
    const o = await started(rpc);
    const a = watch(o.queue.propose([{ op: "item.trim" }]).settled);
    const b = watch(o.queue.propose([{ op: "item.move" }]).settled);
    await vi.waitFor(() => expect(rpc.commitCalls).toHaveLength(1));
    const log = heard(o);
    answer.reject(tooOld);
    await vi.waitFor(() => expect(b.times).toBe(1));
    await settle();
    expect(a.error).toMatchObject({ code: "SERVER_TOO_OLD" });
    expect(b.error).toMatchObject({ code: "SERVER_TOO_OLD" });
    expect(o.handle().withdrawn).toEqual(["t2"]);
    // The player redraws after the last edit it reverted, not before it.
    expect(log.slice(log.lastIndexOf("dropped:t2"))).toContain("session:speculative");
    expect(rpc.commitCalls).toHaveLength(1);
    await o.session.close();
  });

  it("carried_final_refusal_withdraws_queued_then_redraws", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3), snap("B", 3)];
    const answer = deferred<CommittedTx>();
    rpc.commit = (_p, n) => (n === 1 ? answer.promise : new Promise<never>(() => {}));
    const o = await started(rpc);
    const a = watch(o.queue.propose([{ op: "item.trim" }]).settled);
    await vi.waitFor(() => expect(rpc.commitCalls).toHaveLength(1));
    rpc.streams[0]!.fail(finErr("REPLAY_FAILED"));
    await vi.waitFor(() => expect(o.f.sessions).toHaveLength(2));
    const c = watch(o.queue.propose([{ op: "marker.add" }]).settled);
    const log = heard(o);
    answer.reject(finErr("SERVER_TOO_OLD", { serverSchema: 7, clientSchema: 9 }));
    await vi.waitFor(() => expect(c.times).toBe(1));
    await settle();
    expect(a.error).toMatchObject({ code: "SERVER_TOO_OLD" });
    expect(c.error).toMatchObject({ code: "SERVER_TOO_OLD" });
    expect(o.handle(1).withdrawn).toEqual(["t2"]);
    expect(log.slice(log.lastIndexOf("dropped:t2"))).toContain("session:speculative");
    await o.session.close();
  });

  it("old_server_schema_version_is_final", async () => {
    // A server before #720 answers `SCHEMA_VERSION {expected}`: below the edit's schema, the
    // server cannot read this copy's edits at all, so it is final, as `SERVER_TOO_OLD` is.
    const outcome = async (expected: number) => {
      const rpc = new FakeRpc();
      rpc.snapshots = [snap("A", 3)];
      const answer = deferred<CommittedTx>();
      rpc.commit = (_p, n) => (n === 1 ? answer.promise : new Promise<never>(() => {}));
      const o = await started(rpc);
      const a = watch(o.queue.propose([{ op: "item.trim" }]).settled);
      const b = watch(o.queue.propose([{ op: "item.move" }]).settled);
      await vi.waitFor(() => expect(rpc.commitCalls).toHaveLength(1));
      answer.reject(finErr("SCHEMA_VERSION", { expected }));
      await vi.waitFor(() => expect(a.times).toBe(1));
      await settle();
      const out = { a: a.error, b: b.error, sent: rpc.commitCalls.length, withdrawn: [...o.handle().withdrawn] };
      await o.session.close();
      return out;
    };
    const old = await outcome(8);
    expect(old.a).toMatchObject({ code: "SCHEMA_VERSION" });
    expect(old.b).toMatchObject({ code: "SERVER_TOO_OLD", details: { serverSchema: 8, clientSchema: 9 } });
    expect(old).toMatchObject({ sent: 1, withdrawn: ["t2"] });
    // At or above the edit's schema it is that edit's refusal only: the next one goes.
    const newer = await outcome(10);
    expect(newer.b).toBeUndefined();
    expect(newer).toMatchObject({ sent: 2, withdrawn: [] });
  });

  it("carried_old_server_schema_version_is_final", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3), snap("B", 3)];
    const answer = deferred<CommittedTx>();
    rpc.commit = (_p, n) => (n === 1 ? answer.promise : new Promise<never>(() => {}));
    const o = await started(rpc);
    o.queue.propose([{ op: "item.trim" }]);
    await vi.waitFor(() => expect(rpc.commitCalls).toHaveLength(1));
    rpc.streams[0]!.fail(finErr("REPLAY_FAILED"));
    await vi.waitFor(() => expect(o.f.sessions).toHaveLength(2));
    const c = watch(o.queue.propose([{ op: "marker.add" }]).settled);
    answer.reject(finErr("SCHEMA_VERSION", { expected: 8 }));
    await vi.waitFor(() => expect(c.times).toBe(1));
    expect(c.error).toMatchObject({ code: "SERVER_TOO_OLD", details: { serverSchema: 8, clientSchema: 9 } });
    expect(o.handle(1).withdrawn).toEqual(["t2"]);
    await o.session.close();
  });

  it("withdraw_rejects_withdrawn_and_redraws", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3)];
    rpc.commit = () => new Promise<never>(() => {});
    const o = await started(rpc);
    o.queue.propose([{ op: "item.trim" }]);
    const b = watch(o.queue.propose([{ op: "item.move" }]).settled);
    await vi.waitFor(() => expect(rpc.commitCalls).toHaveLength(1));
    const before = o.events.length;
    o.queue.withdraw("t2");
    await vi.waitFor(() => expect(b.times).toBe(1));
    expect(b.error).toMatchObject({ code: "PENDING_DROPPED", details: { reason: "withdrawn" } });
    expect(o.handle().withdrawn).toEqual(["t2"]);
    expect(o.events.slice(before)).toEqual([{ type: "speculative", epoch: 1 }]);
    expect(o.queue.rows()).toEqual([{ txId: "t1", state: "sent" }]);
    await o.session.close();
  });

  it("carried_refusal_drops_it_and_sends_next", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3), snap("B", 3)];
    const answer = deferred<CommittedTx>();
    rpc.commit = (_p, n) => (n === 1 ? answer.promise : new Promise<never>(() => {}));
    const o = await started(rpc);
    const a = watch(o.queue.propose([{ op: "item.trim" }]).settled);
    await vi.waitFor(() => expect(rpc.commitCalls).toHaveLength(1));
    rpc.streams[0]!.fail(finErr("REPLAY_FAILED"));
    await vi.waitFor(() => expect(o.f.sessions).toHaveLength(2));
    const c = watch(o.queue.propose([{ op: "marker.add" }]).settled);
    answer.reject(finErr("EDIT_TOO_NEW", { schemaVersion: 9 }));
    await vi.waitFor(() => expect(a.times).toBe(1));
    expect(a.error).toMatchObject({ code: "EDIT_TOO_NEW" });
    expect(o.notices).toContainEqual(expect.objectContaining({ type: "dropped", txId: "t1" }));
    // Only that edit: the one behind it goes next.
    await vi.waitFor(() => expect(ids(rpc.commitCalls)).toEqual(["t1", "t2"]));
    expect(c.times).toBe(0);
    await o.session.close();
  });

  it("carried_lost_reply_resends_same_form", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3), snap("B", 3)];
    const first = deferred<CommittedTx>();
    rpc.commit = (_p, n) => (n === 1 ? first.promise : new Promise<never>(() => {}));
    const o = await started(rpc);
    const a = watch(o.queue.propose([{ op: "item.trim" }]).settled);
    await vi.waitFor(() => expect(rpc.commitCalls).toHaveLength(1));
    rpc.streams[0]!.fail(finErr("REPLAY_FAILED"));
    await vi.waitFor(() => expect(o.f.sessions).toHaveLength(2));
    first.reject(new Error("socket closed"));
    await vi.waitFor(() => expect(rpc.commitCalls).toHaveLength(2));
    expect(rpc.commitCalls[1]).toEqual(rpc.commitCalls[0]);
    expect(o.queue.rows()).toEqual([{ txId: "t1", state: "carried" }]);
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(2));
    rpc.streams[1]!.pushRecord(record(4, "t1"));
    await vi.waitFor(() => expect(a.value).toEqual({ rev: 4, bindings: {} }));
    await o.session.close();
  });

  it("rebase_conflict_drops_queued", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3)];
    rpc.commit = () => new Promise<never>(() => {});
    const o = await started(rpc);
    const a = watch(o.queue.propose([{ op: "item.trim" }]).settled);
    const b = watch(o.queue.propose([{ op: "item.move" }]).settled);
    await vi.waitFor(() => expect(rpc.commitCalls).toHaveLength(1));
    const conflict = finErr("CONFLICT", { what: "item", id: "i1" });
    o.handle().dropOn.set("t2", conflict);
    rpc.streams[0]!.push(4);
    await vi.waitFor(() => expect(b.times).toBe(1));
    expect(b.error).toEqual(conflict);
    expect(o.notices).toContainEqual({ type: "dropped", txId: "t2", error: conflict });
    expect(a.times).toBe(0);
    expect(o.queue.rows()).toEqual([{ txId: "t1", state: "sent" }]);
    await o.session.close();
  });

  it("mark_sent_trap_drops_the_head_and_goes_on", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3)];
    rpc.commit = (p) => record(4, (p.tx as { txId: string }).txId);
    const reported: unknown[] = [];
    const o = open(rpc, { reportError: (e) => reported.push(e) });
    await o.session.ready;
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(1));
    o.handle().markSentThrows = new Error("RuntimeError: unreachable");
    const a = watch(o.queue.propose([{ op: "item.trim" }]).settled);
    await vi.waitFor(() => expect(a.times).toBe(1));
    expect(a.error).toMatchObject({ code: "INTERNAL" });
    expect(reported).toHaveLength(1);
    // The queue is not wedged: the next edit is sent.
    o.queue.propose([{ op: "item.move" }]);
    await vi.waitFor(() => expect(ids(rpc.commitCalls)).toEqual(["t2"]));
    await o.session.close();
  });
});

// `PendingQueue` (#321, arch D50, plan Task 5): a sent edit carried across a rewind or rebuild
// (Fable ruling, 2026-11-27). It is never sent again, and no answer is judged by itself:
// `tx.get` on the new history says whether it survived. With `FakeRpc` and `FakePendingSession`.
import type { CommittedTx } from "@finisher/core-types";
import { describe, expect, it, vi } from "vitest";
import type { TxGetWire } from "../src/session/rpc.ts";
import { FakeRpc, finErr, gen } from "./support/fake-rpc.ts";
import { deferred, open, settle, snap, started, watch } from "./support/pending-kit.ts";

/** The record `tx.get` finds on the new history (its branch named, as the store's are). */
const onMain = (rev: number, txId: string): CommittedTx => ({ rev, id: `tx${rev}`, tx: { txId, branch: "main" }, bindings: { $c: "c7" } }) as unknown as CommittedTx;

/** `t1` sent on generation 0; the stream ends with a rewind and the new snapshot is generation 1 at `rev`. */
async function crossed(rpc: FakeRpc, rev = 4) {
  rpc.snapshots = [snap("A", 3, 0), snap("B", rev, 1)];
  const o = await started(rpc);
  const s = watch(o.queue.propose([{ op: "item.trim" }]).settled);
  await vi.waitFor(() => expect(rpc.commitCalls).toHaveLength(1));
  rpc.streams[0]!.fail(finErr("HISTORY_REWOUND", { branch: "main", rev: 3 }));
  await vi.waitFor(() => expect(o.f.sessions).toHaveLength(2));
  return { ...o, s };
}

describe("a sent edit across a rewind", () => {
  it("changed_generation_set_aside_rejects", async () => {
    const rpc = new FakeRpc();
    const lost = deferred<CommittedTx>();
    rpc.commit = () => lost.promise;
    rpc.get = () => ({ kind: "setAside", setAside: { txId: "t1", branch: "main", reason: "SUPERSEDED", origin: "local" } });
    const { s, session, notices } = await crossed(rpc);
    lost.reject(new Error("socket closed"));
    await vi.waitFor(() => expect(s.times).toBe(1));
    // Never resent: the store would commit a retry whose base is below the fork.
    expect(rpc.commitCalls).toHaveLength(1);
    expect(rpc.getCalls).toEqual([{ projectId: "p1", txId: "t1" }]);
    expect(s.error).toMatchObject({ code: "HISTORY_REWOUND" });
    expect(s.error!.details).toEqual({
      branch: "main",
      reason: "GENERATION",
      generation: 1,
      incarnation: "inc-1",
      expected: 0,
      expectedIncarnation: "inc-1",
      status: "setAside",
      setAside: { reason: "SUPERSEDED", origin: "local" },
    });
    expect(notices.filter((n) => n.type === "dropped")).toHaveLength(1);
    await session.close();
  });

  it("changed_generation_survivor_resolves", async () => {
    const rpc = new FakeRpc();
    const lost = deferred<CommittedTx>();
    rpc.commit = () => lost.promise;
    rpc.get = () => ({ kind: "committed", record: onMain(4, "t1") }) as unknown as TxGetWire;
    const { s, session, notices } = await crossed(rpc, 4);
    lost.reject(new Error("socket closed"));
    // It survived the rewind: the new snapshot (rev 4) already holds it, so it resolves, not drops.
    await vi.waitFor(() => expect(s.value).toEqual({ rev: 4, bindings: { $c: "c7" } }));
    expect(notices.filter((n) => n.type === "dropped")).toEqual([]);
    expect(rpc.commitCalls).toHaveLength(1);
    await session.close();
  });

  it("changed_generation_survivor_waits_for_record", async () => {
    const rpc = new FakeRpc();
    const lost = deferred<CommittedTx>();
    rpc.commit = () => lost.promise;
    rpc.get = () => ({ kind: "committed", record: onMain(5, "t1") }) as unknown as TxGetWire;
    const { s, session } = await crossed(rpc, 4);
    lost.reject(new Error("socket closed"));
    await vi.waitFor(() => expect(rpc.getCalls).toHaveLength(1));
    await settle();
    // Committed past the handle's rev: its record settles it.
    expect(s.times).toBe(0);
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(2));
    rpc.streams[1]!.pushRecord(onMain(5, "t1"));
    await vi.waitFor(() => expect(s.value).toEqual({ rev: 5, bindings: { $c: "c7" } }));
    await session.close();
  });

  it("changed_generation_unseen_rejects", async () => {
    const rpc = new FakeRpc();
    const lost = deferred<CommittedTx>();
    rpc.commit = () => lost.promise;
    rpc.get = () => ({ kind: "unseen" });
    const { s, session } = await crossed(rpc);
    lost.reject(new Error("socket closed"));
    await vi.waitFor(() => expect(s.times).toBe(1));
    expect(s.error).toMatchObject({ code: "HISTORY_REWOUND", details: { reason: "GENERATION", status: "unseen" } });
    expect(s.error!.details).not.toHaveProperty("rev");
    await session.close();
  });

  it("changed_generation_ack_asks_tx_get", async () => {
    const rpc = new FakeRpc();
    const ack = deferred<CommittedTx>();
    const told = deferred<TxGetWire>();
    rpc.commit = () => ack.promise;
    rpc.get = () => told.promise;
    const { s, session } = await crossed(rpc, 4);
    // An answer of the lost history: not judged by itself, even at or below the handle's rev.
    ack.resolve(onMain(4, "t1"));
    await vi.waitFor(() => expect(rpc.getCalls).toHaveLength(1));
    await settle();
    expect(s.times).toBe(0);
    told.resolve({ kind: "committed", record: onMain(3, "t1") } as unknown as TxGetWire);
    await vi.waitFor(() => expect(s.value).toEqual({ rev: 3, bindings: { $c: "c7" } }));
    await session.close();
  });

  it("changed_generation_refusal_drops_without_tx_get", async () => {
    const rpc = new FakeRpc();
    const answer = deferred<CommittedTx>();
    rpc.commit = () => answer.promise;
    const { s, session } = await crossed(rpc);
    const conflict = finErr("CONFLICT", { what: "item", id: "i1" });
    answer.reject(conflict);
    // The store dedupes first, so a refusal means it is committed nowhere: the server's error stands.
    await vi.waitFor(() => expect(s.times).toBe(1));
    expect(s.error).toEqual(conflict);
    expect(rpc.getCalls).toEqual([]);
    await session.close();
  });

  it("crossed_lost_send_is_never_resent", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3, 0), snap("B", 4, 1)];
    rpc.commit = () => {
      throw new Error("socket closed");
    };
    rpc.get = () => ({ kind: "unseen" });
    // The resend's backoff is still sleeping when the rewind lands.
    const o = open(rpc, { sleep: () => new Promise<void>(() => {}) });
    await o.session.ready;
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(1));
    const s = watch(o.queue.propose([{ op: "item.trim" }]).settled);
    await vi.waitFor(() => expect(rpc.commitCalls).toHaveLength(1));
    rpc.streams[0]!.fail(finErr("HISTORY_REWOUND", { branch: "main", rev: 3 }));
    await vi.waitFor(() => expect(s.times).toBe(1));
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(2));
    await settle();
    // The reopened stream asks again at once for a lost send; a crossed one is asked about instead.
    expect(rpc.commitCalls).toHaveLength(1);
    expect(s.error).toMatchObject({ details: { status: "unseen" } });
    await o.session.close();
  });

  it("tx_get_transport_failure_retries", async () => {
    const rpc = new FakeRpc();
    const lost = deferred<CommittedTx>();
    rpc.commit = () => lost.promise;
    rpc.get = (_p, n) => {
      if (n === 1) throw new Error("socket closed");
      return { kind: "committed", record: onMain(4, "t1") } as unknown as TxGetWire;
    };
    const { s, session } = await crossed(rpc, 4);
    lost.reject(new Error("socket closed"));
    await vi.waitFor(() => expect(s.value).toMatchObject({ rev: 4 }));
    expect(rpc.getCalls).toHaveLength(2);
    expect(rpc.commitCalls).toHaveLength(1);
    await session.close();
  });

  it("stale_tx_get_backoff_asks_nothing", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3, 0), snap("B", 4, 1)];
    const lost = deferred<CommittedTx>();
    rpc.commit = () => lost.promise;
    // The first two `tx.get`s are lost; the third answers.
    rpc.get = (_p, n) => {
      if (n <= 2) throw new Error("socket closed");
      return { kind: "committed", record: onMain(4, "t1") } as unknown as TxGetWire;
    };
    const wakes: Array<() => void> = [];
    const o = open(rpc, { sleep: () => new Promise<void>((r) => wakes.push(r)) });
    await o.session.ready;
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(1));
    const s = watch(o.queue.propose([{ op: "item.trim" }]).settled);
    await vi.waitFor(() => expect(rpc.commitCalls).toHaveLength(1));
    rpc.streams[0]!.fail(finErr("HISTORY_REWOUND", { branch: "main", rev: 3 }));
    await vi.waitFor(() => expect(o.f.sessions).toHaveLength(2));
    lost.reject(new Error("socket closed"));
    await vi.waitFor(() => expect(rpc.getCalls).toHaveLength(1));
    await vi.waitFor(() => expect(wakes).toHaveLength(1));
    // The stream reopens while the first backoff sleeps: it asks at once, and that one is lost too.
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(2));
    rpc.streams[1]!.fail(new Error("socket closed"));
    await vi.waitFor(() => expect(rpc.getCalls).toHaveLength(2));
    await vi.waitFor(() => expect(wakes).toHaveLength(2));
    // The older backoff wakes first: it is stale, so it asks nothing (not even the newer one's ask, early).
    wakes[0]!();
    await settle();
    expect(rpc.getCalls).toHaveLength(2);
    expect(s.times).toBe(0);
    // The newer one asks, once.
    wakes[1]!();
    await vi.waitFor(() => expect(s.value).toMatchObject({ rev: 4 }));
    await settle();
    expect(rpc.getCalls).toHaveLength(3);
    await o.session.close();
  });

  it("tx_get_refused_drops_unknown", async () => {
    const rpc = new FakeRpc();
    const lost = deferred<CommittedTx>();
    rpc.commit = () => lost.promise;
    rpc.get = () => {
      throw finErr("PROJECT_NOT_FOUND", { projectId: "p1" });
    };
    const { s, session } = await crossed(rpc);
    lost.reject(new Error("socket closed"));
    await vi.waitFor(() => expect(s.times).toBe(1));
    expect(s.error).toMatchObject({ code: "HISTORY_REWOUND", details: { status: "unknown", cause: "PROJECT_NOT_FOUND" } });
    await session.close();
  });

  it("replaced_during_tx_get_asks_again", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3, 0), snap("B", 4, 1), snap("C", 4, 2)];
    const lost = deferred<CommittedTx>();
    const first = deferred<TxGetWire>();
    rpc.commit = () => lost.promise;
    rpc.get = (_p, n) => (n === 1 ? first.promise : ({ kind: "committed", record: onMain(4, "t1") } as unknown as TxGetWire));
    const o = await started(rpc);
    const s = watch(o.queue.propose([{ op: "item.trim" }]).settled);
    await vi.waitFor(() => expect(rpc.commitCalls).toHaveLength(1));
    rpc.streams[0]!.fail(finErr("HISTORY_REWOUND", { branch: "main", rev: 3 }));
    await vi.waitFor(() => expect(o.f.sessions).toHaveLength(2));
    lost.reject(new Error("socket closed"));
    await vi.waitFor(() => expect(rpc.getCalls).toHaveLength(1));
    // Rewound again while `tx.get` is out: its answer is of the handle before, so it is asked afresh.
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(2));
    rpc.streams[1]!.fail(finErr("HISTORY_REWOUND", { branch: "main", rev: 4 }));
    await vi.waitFor(() => expect(o.f.sessions).toHaveLength(3));
    await vi.waitFor(() => expect(rpc.getCalls).toHaveLength(2));
    first.resolve({ kind: "unseen" });
    await vi.waitFor(() => expect(s.value).toMatchObject({ rev: 4 }));
    expect(o.notices.filter((n) => n.type === "dropped")).toEqual([]);
    await o.session.close();
  });
});

describe("the same generation is unchanged", () => {
  it("same_generation_lost_reply_is_resent_not_asked", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3, 0), snap("B", 3, 0)];
    const lost = deferred<CommittedTx>();
    rpc.commit = (_p, n) => (n === 1 ? lost.promise : new Promise<never>(() => {}));
    const { queue, session, f } = await started(rpc);
    queue.propose([{ op: "item.trim" }]);
    await vi.waitFor(() => expect(rpc.commitCalls).toHaveLength(1));
    rpc.streams[0]!.fail(finErr("REPLAY_FAILED"));
    await vi.waitFor(() => expect(f.sessions).toHaveLength(2));
    lost.reject(new Error("socket closed"));
    await vi.waitFor(() => expect(rpc.commitCalls).toHaveLength(2));
    expect(rpc.getCalls).toEqual([]);
    expect(gen(0)).toEqual(rpc.commitCalls[1]!.generation);
    await session.close();
  });
});

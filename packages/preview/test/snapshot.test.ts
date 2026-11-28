import { readFileSync } from "node:fs";
import { isKnownCode } from "@finisher/contracts/errors";
import { describe, expect, it, vi } from "vitest";
import type { FinErrorLike, SnapshotGetResult } from "../src/session/rpc.ts";
import { PreviewSession, type SessionEvent } from "../src/session/snapshot.ts";
import { FakeRpc, fakeFactory, finErr, gen } from "./support/fake-rpc.ts";

const snap = (project: string, rev: number, n = 0) => ({ project, rev, generation: gen(n) });

function open(rpc: FakeRpc) {
  const f = fakeFactory();
  const events: SessionEvent[] = [];
  const session = PreviewSession.start({
    rpc,
    projectId: "p1",
    branch: "main",
    fromSnapshot: f.fromSnapshot,
    sleep: async () => {},
  });
  session.on((e) => events.push(e));
  return { session, f, events };
}

describe("PreviewSession", () => {
  it("subscribe_passes_snapshot_generation", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [{ project: "A", rev: 7, generation: gen(3, "inc-9") }];
    const { session, f } = open(rpc);
    await session.ready;
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(1));
    expect(rpc.snapshotCalls).toEqual([{ projectId: "p1", branch: "main" }]);
    expect(rpc.streams[0]?.params).toEqual({ projectId: "p1", branch: "main", fromRev: 7, generation: gen(3, "inc-9") });
    expect(f.sessions[0]?.generation).toBe(JSON.stringify(gen(3, "inc-9")));
    await session.close();
  });

  it("ops_stream_applies_in_order", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3)];
    const { session, f, events } = open(rpc);
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(1));
    for (const r of [4, 5, 6]) rpc.streams[0]?.push(r);
    await vi.waitFor(() => expect(session.current().rev).toBe(6));
    expect(f.sessions[0]?.applied).toEqual([4, 5, 6]);
    expect(events.filter((e) => e.type === "applied").map((e) => (e as { rev: number }).rev)).toEqual([4, 5, 6]);
    expect(rpc.snapshotCalls).toHaveLength(1);
    await session.close();
  });

  it("rev_gap_resnapshots", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3), snap("A2", 9)];
    const { session, f, events } = open(rpc);
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(1));
    rpc.streams[0]?.push(5); // 4 is missing
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(2));
    expect(rpc.snapshotCalls).toHaveLength(2);
    expect(rpc.streams[0]?.isAborted).toBe(true);
    expect((session.current() as unknown as { project: string }).project).toBe("A2");
    expect(rpc.streams[1]?.params.fromRev).toBe(9);
    expect(f.sessions[0]?.rev).toBe(3);
    expect(events.filter((e) => e.type === "snapshot").map((e) => (e as { reason: string }).reason)).toEqual(["start", "revGap"]);
    await session.close();
  });

  it("rewind_resnapshots_even_with_reused_revs", async () => {
    const rpc = new FakeRpc();
    // The rewind put new history under the same revision numbers: rev 5 again, one generation on.
    rpc.snapshots = [snap("old", 5, 0), snap("new", 5, 1)];
    const { session, f } = open(rpc);
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(1));
    rpc.streams[0]?.push(6);
    await vi.waitFor(() => expect(session.current().rev).toBe(6));
    rpc.streams[0]?.fail(finErr("HISTORY_REWOUND", { branch: "main", rev: 6, generation: gen(1) }));
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(2));
    expect(rpc.streams[1]?.params).toEqual({ projectId: "p1", branch: "main", fromRev: 5, generation: gen(1) });
    // Nothing of the old history is applied after the new one was taken.
    rpc.streams[0]?.push(7);
    rpc.streams[1]?.push(6);
    await vi.waitFor(() => expect(f.sessions[1]?.applied).toEqual([6]));
    expect((session.current() as unknown as { project: string }).project).toBe("new");
    expect(f.sessions[0]?.applied).toEqual([6]);
    expect(session.current().rev).toBe(6);
    await session.close();
  });

  it("lagged_and_reconnect_resnapshot", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 1), snap("B", 2), snap("C", 3), snap("D", 4), snap("E", 5)];
    const { session, events } = open(rpc);
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(1));
    // lagged: the server ended the stream with HISTORY_REWOUND {reason: EVENTS_LAGGED}
    rpc.streams[0]?.fail(finErr("HISTORY_REWOUND", { branch: "main", rev: 0, reason: "EVENTS_LAGGED" }));
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(2));
    // reconnect: the stream ends without an error (a closed connection) ...
    rpc.streams[1]?.end();
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(3));
    // ... or with a transport error, or with ENGINE_CLOSED.
    rpc.streams[2]?.fail(new Error("socket closed"));
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(4));
    rpc.streams[3]?.fail(finErr("ENGINE_CLOSED", { reason: "evicted" }));
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(5));
    expect(rpc.snapshotCalls).toHaveLength(5);
    expect(events.filter((e) => e.type === "snapshot").map((e) => (e as { reason: string }).reason)).toEqual(["start", "lagged", "reconnect", "reconnect", "reconnect"]);
    expect(session.epoch).toBe(5);
    await session.close();
  });

  it("a_snapshot_that_fails_is_retried_with_backoff_a_refusal_ends_the_session", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [new Error("offline"), finErr("SERVER_TIMEOUT"), snap("A", 1)];
    const delays: number[] = [];
    const f = fakeFactory();
    const session = PreviewSession.start({ rpc, projectId: "p1", branch: "main", fromSnapshot: f.fromSnapshot, sleep: async (ms) => void delays.push(ms) });
    await session.ready;
    expect(delays).toEqual([250, 500]);

    const refused = new FakeRpc();
    refused.snapshots = [finErr("PROJECT_NOT_FOUND")];
    const s2 = PreviewSession.start({ rpc: refused, projectId: "p1", branch: "main", fromSnapshot: f.fromSnapshot, sleep: async () => {} });
    await expect(s2.ready).rejects.toMatchObject({ code: "PROJECT_NOT_FOUND" });
    expect(refused.snapshotCalls).toHaveLength(1);
    await session.close();
  });

  it("a_snapshot_without_a_generation_is_refused", async () => {
    const rpc = new FakeRpc();
    // A malformed answer off the wire, which the types rule out.
    rpc.snapshots = [{ project: "A", rev: 1 } as unknown as SnapshotGetResult];
    const { session } = open(rpc);
    await expect(session.ready).rejects.toMatchObject({ code: "INVALID_FORMAT" });
  });

  it("close_aborts_the_stream_and_frees_the_handle", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 1)];
    const { session, f } = open(rpc);
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(1));
    await session.close();
    expect(rpc.streams[0]?.isAborted).toBe(true);
    expect(f.sessions[0]?.freed).toBe(true);
    expect(() => session.current()).toThrow();
  });
});

describe("PreviewSession fixes", () => {
  const closeWithin = (session: { close(): Promise<void> }, ms = 1_000) =>
    Promise.race([session.close().then(() => "closed"), new Promise((r) => setTimeout(() => r("hung"), ms))]);

  it("close_before_the_first_snapshot_rejects_ready", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [new Error("offline")]; // every snapshot fails: the session keeps backing off
    const f = fakeFactory();
    const session = PreviewSession.start({ rpc, projectId: "p1", branch: "main", fromSnapshot: f.fromSnapshot, sleep: (_ms, signal) => new Promise((r) => signal.addEventListener("abort", () => r(), { once: true })) });
    await vi.waitFor(() => expect(rpc.snapshotCalls).toHaveLength(1));
    const settled = Promise.race([session.ready.then(() => "resolved", (e: unknown) => e), new Promise((r) => setTimeout(() => r("pending"), 500))]);
    await session.close();
    expect(await settled).toMatchObject({ code: "PREVIEW_SESSION_CLOSED" });
  });

  it("close_while_snapshot_get_is_in_flight_returns", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = ["hang"];
    const { session } = open(rpc);
    await vi.waitFor(() => expect(rpc.snapshotCalls).toHaveLength(1));
    expect(await closeWithin(session)).toBe("closed");
    await expect(session.ready).rejects.toMatchObject({ code: "PREVIEW_SESSION_CLOSED" });
  });

  it("a_listener_that_throws_on_applied_does_not_resnapshot", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 1), snap("B", 9)];
    const reported: unknown[] = [];
    const f = fakeFactory();
    const session = PreviewSession.start({ rpc, projectId: "p1", branch: "main", fromSnapshot: f.fromSnapshot, sleep: async () => {}, reportError: (e) => void reported.push(e) });
    const seen: number[] = [];
    session.on((e) => {
      if (e.type === "applied") throw new Error("ui bug");
    });
    session.on((e) => void (e.type === "applied" && seen.push(e.rev)));
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(1));
    rpc.streams[0]?.push(2);
    rpc.streams[0]?.push(3);
    await vi.waitFor(() => expect(session.current().rev).toBe(3));
    await new Promise((r) => setTimeout(r, 10));
    expect(seen).toEqual([2, 3]); // the listener after the broken one still hears every event
    expect(rpc.snapshotCalls).toHaveLength(1);
    expect(reported).toHaveLength(2);
    await session.close();
  });

  it("a_listener_that_throws_on_snapshot_does_not_stop_the_session", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 1)];
    const reported: unknown[] = [];
    const f = fakeFactory();
    const session = PreviewSession.start({ rpc, projectId: "p1", branch: "main", fromSnapshot: f.fromSnapshot, sleep: async () => {}, reportError: (e) => void reported.push(e) });
    session.on((e) => {
      if (e.type === "snapshot") throw new Error("ui bug");
    });
    await session.ready;
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(1));
    rpc.streams[0]?.push(2);
    await vi.waitFor(() => expect(session.current().rev).toBe(2));
    expect(reported).toHaveLength(1);
    expect(await closeWithin(session)).toBe("closed");
  });

  it("short_streams_that_apply_then_end_back_off_long_ones_reconnect_at_once", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 1)];
    const clock = { t: 0 };
    const delays: number[] = [];
    const f = fakeFactory();
    const session = PreviewSession.start({ rpc, projectId: "p1", branch: "main", fromSnapshot: f.fromSnapshot, now: () => clock.t, sleep: async (ms) => void delays.push(ms) });
    // Four streams in a row each apply one record and lag at once.
    for (let i = 0; i < 4; i++) {
      await vi.waitFor(() => expect(rpc.streams).toHaveLength(i + 1));
      rpc.streams[i]?.push(2);
      rpc.streams[i]?.fail(finErr("HISTORY_REWOUND", { reason: "EVENTS_LAGGED" }));
    }
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(5));
    expect(delays).toEqual([250, 500, 1_000]);
    // A stream that stayed healthy for a minute reconnects without a delay.
    clock.t += 60_000;
    rpc.streams[4]?.end();
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(6));
    expect(delays).toEqual([250, 500, 1_000]);
    await session.close();
  });

  it("rev_unavailable_resnapshots", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3), snap("B", 8)];
    const { session, events } = open(rpc);
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(1));
    // The rev subscribed from can no longer be read (folded): read the branch again.
    rpc.streams[0]?.fail(finErr("REV_UNAVAILABLE", { branch: "main", rev: 3, reason: "folded" }));
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(2));
    expect(rpc.streams[1]?.params.fromRev).toBe(8);
    expect(events.filter((e) => e.type === "snapshot").map((e) => (e as { reason: string }).reason)).toEqual(["start", "revUnavailable"]);
    await session.close();
  });

  it("rev_unavailable_from_snapshot_is_final", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [finErr("REV_UNAVAILABLE", { branch: "main", rev: 3 }), snap("A", 3)];
    const { session } = open(rpc);
    await expect(session.ready).rejects.toMatchObject({ code: "REV_UNAVAILABLE" });
    expect(rpc.snapshotCalls).toHaveLength(1);
    await session.close();
  });

  it("base_rev_ahead_resnapshots_only_a_kept_handle", async () => {
    const rpc = new FakeRpc();
    rpc.snapshots = [snap("A", 3), snap("B", 2)];
    const { session, events } = open(rpc);
    let holds = true;
    session.attach({ applied: () => {}, replaced: () => {}, opened: () => {}, holds: () => holds, closed: () => {} });
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(1));
    // Something is pending: the lost stream keeps the handle and subscribes again from rev 3.
    rpc.streams[0]?.end();
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(2));
    expect(rpc.snapshotCalls).toHaveLength(1);
    // That start is past the branch's head now: read it again.
    holds = false;
    rpc.streams[1]?.fail(finErr("BASE_REV_AHEAD", { baseRev: 3, head: 2 }));
    await vi.waitFor(() => expect(rpc.streams).toHaveLength(3));
    expect(rpc.streams[2]?.params.fromRev).toBe(2);
    expect(events.filter((e) => e.type === "snapshot").map((e) => (e as { reason: string }).reason)).toEqual(["start", "revUnavailable"]);
    // From a fresh handle's own stream it is final.
    rpc.streams[2]?.fail(finErr("BASE_REV_AHEAD", { baseRev: 2, head: 1 }));
    await vi.waitFor(() => expect(events.at(-1)).toMatchObject({ type: "error", error: { code: "BASE_REV_AHEAD" } }));
    await session.close();
  });
});

describe("the codes the session acts on (#323)", () => {
  it("retryable codes are catalogue codes", () => {
    const src = readFileSync(new URL("../src/session/snapshot.ts", import.meta.url), "utf8");
    const retryable = /const RETRYABLE = new Set\(\[([^\]]*)\]\)/.exec(src)?.[1] ?? "";
    const reasons = /function reasonOf[\s\S]*?\n}/.exec(src)?.[0] ?? "";
    const codes = [...`${retryable} ${reasons}`.matchAll(/"([A-Z][A-Z0-9_]+)"/g)].map((m) => m[1]!);
    expect(codes).toContain("REV_GAP");
    expect(codes).toContain("HISTORY_REWOUND");
    // `EVENTS_LAGGED` is HISTORY_REWOUND's `details.reason`, not a code.
    for (const code of codes.filter((c) => c !== "EVENTS_LAGGED")) expect(isKnownCode(code), code).toBe(true);
  });

  // #323 Task 3b: a code this page does not know is retried by the class the server stamped.
  const outcome = async (error: FinErrorLike): Promise<"retried" | "final"> => {
    const rpc = new FakeRpc();
    rpc.snapshots = [error, snap("A", 1)];
    const session = PreviewSession.start({ rpc, projectId: "p1", branch: "main", fromSnapshot: fakeFactory().fromSnapshot, sleep: async () => {} });
    const ready = await session.ready.then(
      () => "retried" as const,
      () => "final" as const,
    );
    await session.close();
    expect(rpc.snapshotCalls).toHaveLength(ready === "retried" ? 2 : 1);
    return ready;
  };
  const withClass = (code: string, cls?: string): FinErrorLike => (cls === undefined ? finErr(code) : { ...finErr(code), class: cls });

  it("a known code keeps the page's own rules whatever class it carries", async () => {
    expect(await outcome(withClass("PROJECT_NOT_FOUND", "unavailable"))).toBe("final");
    expect(await outcome(withClass("ENGINE_CLOSED", "validation"))).toBe("retried");
  });

  it("an unknown code stamped unavailable is retried", async () => {
    expect(await outcome(withClass("A_NEWER_SERVERS_CODE", "unavailable"))).toBe("retried");
  });

  it("an unknown code with any other class, an unknown class or none is final", async () => {
    for (const cls of ["conflict", "internal", "sometimes", "Unavailable", undefined]) {
      expect(await outcome(withClass("A_NEWER_SERVERS_CODE", cls)), String(cls)).toBe("final");
    }
  });
});

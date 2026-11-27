// `Presence` (#321, arch D50, plan Task 9): the client's half of the presence channel. The local
// drag (`"self"`) is published throttled and cleared at once on the drop; other senders' drags on
// the same branch are transient overlays in the core under Task 7's frame rule, in a fixed order;
// playheads, selections, agents and other branches are listed, never drawn. With a fake clock, a
// fake session whose handle records its overlays, and a scripted `presence.*` RPC.
import { PRESENCE_DRAG_OPS_MAX, PRESENCE_REFRESH_MS, PRESENCE_SELECTION_MAX, PRESENCE_TTL_MS } from "@finisher/contracts";
import { describe, expect, it } from "vitest";
import { PRESENCE_LIMITS, Presence, type PresenceHandle, type PresenceItemWire, type PresenceUpdateParams, type PresenceUpdateResult } from "../src/session/presence.ts";
import type { SessionEvent } from "../src/session/snapshot.ts";
import { deferred, settle } from "./support/pending-kit.ts";

const gen = (n: number) => ({ incarnation: "inc-1", n });

/** Timers on a clock the test moves. */
class Clock {
  t = 0;
  #next = 0;
  readonly #due = new Map<number, { at: number; f: () => void }>();
  readonly now = (): number => this.t;
  readonly set = (f: () => void, ms: number): unknown => {
    const id = ++this.#next;
    this.#due.set(id, { at: this.t + Math.max(0, ms), f });
    return id;
  };
  readonly clear = (h: unknown): void => void this.#due.delete(h as number);
  /** Moves to `t + ms`, running every timer that falls due on the way, in time order. */
  async advance(ms: number): Promise<void> {
    const end = this.t + ms;
    for (;;) {
      await settle();
      const [id, next] = [...this.#due.entries()].sort((a, b) => a[1].at - b[1].at || a[0] - b[0])[0] ?? [];
      if (next === undefined || next.at > end) break;
      this.#due.delete(id!);
      this.t = next.at;
      next.f();
    }
    this.t = end;
    await settle();
  }
}

/** A handle that keeps its overlays as the core does: by key, at most 8, a refused call changes nothing. */
class FakeHandle implements PresenceHandle {
  rev: number;
  generation: string | undefined;
  readonly overlays = new Map<string, string>();
  /** Ops (JSON) the core refuses. */
  refuse = new Set<string>();
  constructor(rev = 5, n = 0) {
    this.rev = rev;
    this.generation = JSON.stringify(gen(n));
  }
  apply(): number {
    return this.rev;
  }
  setTransient(key: string, opsJson: string): void {
    if (this.refuse.has(opsJson)) throw { code: "INVALID_FORMAT", message: "refused", details: {} };
    if (!this.overlays.has(key) && this.overlays.size >= 8) throw { code: "PENDING_FULL", message: "full", details: { limit: 8 } };
    this.overlays.set(key, opsJson);
  }
  clearTransient(key: string): void {
    this.overlays.delete(key);
  }
  /** The overlays in the core's drawing order (key order, `"self"` last), as parsed ops. */
  drawn(): unknown[] {
    const keys = [...this.overlays.keys()].filter((k) => k !== "self").sort();
    if (this.overlays.has("self")) keys.push("self");
    return keys.map((k) => JSON.parse(this.overlays.get(k)!));
  }
}

class FakeSession {
  handle = new FakeHandle();
  changes = 0;
  readonly #listeners = new Set<(e: SessionEvent) => void>();
  current(): FakeHandle {
    return this.handle;
  }
  on(l: (e: SessionEvent) => void): () => void {
    this.#listeners.add(l);
    return () => void this.#listeners.delete(l);
  }
  changed(): void {
    this.changes++;
  }
  emit(e: SessionEvent): void {
    for (const l of this.#listeners) l(e);
  }
}

/** One `presence.subscribe` call. */
class ItemStream {
  isAborted = false;
  readonly #queue: Array<{ item: PresenceItemWire } | { end: true } | { error: unknown }> = [];
  #wake: (() => void) | null = null;
  constructor(signal: AbortSignal) {
    signal.addEventListener("abort", () => ((this.isAborted = true), this.#wake?.()));
  }
  push(item: unknown): void {
    this.#queue.push({ item: item as PresenceItemWire });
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
  async *iterate(): AsyncGenerator<PresenceItemWire> {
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

class FakePresenceRpc {
  readonly streams: ItemStream[] = [];
  readonly updates: PresenceUpdateParams[] = [];
  answer: (p: PresenceUpdateParams, n: number) => PresenceUpdateResult | Promise<PresenceUpdateResult> = () => ({ accepted: true });
  presenceSubscribe(_p: { projectId: string }, signal: AbortSignal): AsyncIterable<PresenceItemWire> {
    const s = new ItemStream(signal);
    this.streams.push(s);
    return s.iterate();
  }
  async presenceUpdate(p: PresenceUpdateParams): Promise<PresenceUpdateResult> {
    this.updates.push(p);
    return this.answer(p, this.updates.length);
  }
  get stream(): ItemStream {
    return this.streams.at(-1)!;
  }
}

async function start(o: { rev?: number } = {}) {
  const clock = new Clock();
  const session = new FakeSession();
  if (o.rev !== undefined) session.handle.rev = o.rev;
  const rpc = new FakePresenceRpc();
  const presence = Presence.start({ rpc, projectId: "p1", branch: "main", session, now: clock.now, timers: clock, sleep: async () => {} });
  await clock.advance(0);
  return { clock, session, rpc, presence, handle: () => session.handle };
}

const trim = (delta: string) => [{ op: "item.trim", item: "i1", edge: "start", delta, mode: "ripple" }];
const ALICE = { kind: "device", id: "d-alice", subjectId: "u-alice" };

/** A `state` item as the wire carries it (`presence`, `seen`, `speed`, `subjectId`, `session`). */
function stateItem(connection: string, presence: Record<string, unknown>, o: { branch?: string; age?: number; sender?: Record<string, unknown> } = {}) {
  return { type: "state", sender: o.sender ?? ALICE, connection, branch: o.branch ?? "main", age: o.age ?? 0, presence };
}
const dragOf = (connection: string, ops: unknown[], o: { rev?: number; n?: number; branch?: string; age?: number } = {}) =>
  stateItem(connection, { seen: { generation: gen(o.n ?? 0), rev: o.rev ?? 5 }, drag: { branch: o.branch ?? "main", ops } }, o);
const leftOf = (connection: string) => ({ type: "left", sender: ALICE, connection });

describe("Presence", () => {
  it("limits_match_the_contract", () => {
    expect(PRESENCE_LIMITS).toEqual({ refreshMs: PRESENCE_REFRESH_MS, ttlMs: PRESENCE_TTL_MS, dragOpsMax: PRESENCE_DRAG_OPS_MAX, selectionMax: PRESENCE_SELECTION_MAX, publishPerS: 20, overlaysMax: 8 });
  });

  it("publishes_self_transient_throttled", async () => {
    const { clock, rpc, presence, handle } = await start();
    presence.drag(trim("1/30"));
    expect(handle().overlays.get("self")).toBe(JSON.stringify(trim("1/30")));
    await clock.advance(0);
    expect(rpc.updates).toEqual([{ projectId: "p1", branch: "main", state: { at: { generation: gen(0), rev: 5 }, drag: { branch: "main", ops: trim("1/30") } } }]);
    // Moves 10 ms apart: the latest goes out 50 ms after the last send (trailing edge), no sooner.
    await clock.advance(10);
    presence.drag(trim("2/30"));
    await clock.advance(10);
    presence.drag(trim("3/30"));
    await clock.advance(20);
    expect(rpc.updates).toHaveLength(1);
    await clock.advance(10);
    expect(rpc.updates).toHaveLength(2);
    expect(rpc.updates[1]!.state.drag?.ops).toEqual(trim("3/30"));
    // A second of moves every 10 ms: at most 20 sends.
    for (let i = 0; i < 100; i++) {
      presence.drag(trim(`${i + 4}/30`));
      await clock.advance(10);
    }
    await clock.advance(50);
    const inSecond = rpc.updates.length - 2;
    expect(inSecond).toBeGreaterThanOrEqual(19);
    expect(inSecond).toBeLessThanOrEqual(21);
    expect(rpc.updates.at(-1)!.state.drag?.ops).toEqual(trim("103/30"));
    // Held still: refreshed every 4 s while set.
    const before = rpc.updates.length;
    await clock.advance(PRESENCE_REFRESH_MS);
    expect(rpc.updates).toHaveLength(before + 1);
    expect(rpc.updates.at(-1)!.state.drag?.ops).toEqual(trim("103/30"));
  });

  it("clears_on_drop", async () => {
    const { clock, rpc, presence, handle, session } = await start();
    presence.drag(trim("1/30"));
    await clock.advance(100);
    const changes = session.changes;
    presence.drag(null);
    expect(handle().overlays.has("self")).toBe(false);
    expect(session.changes).toBeGreaterThan(changes);
    await clock.advance(0);
    expect(rpc.updates.at(-1)).toEqual({ projectId: "p1", branch: "main", state: {} });
    // An empty state is not refreshed.
    const n = rpc.updates.length;
    await clock.advance(PRESENCE_TTL_MS * 2);
    expect(rpc.updates).toHaveLength(n);
  });

  it("final_clear_bypasses_throttle", async () => {
    const { clock, rpc, presence } = await start();
    presence.drag(trim("1/30"));
    await clock.advance(10);
    presence.drag(trim("2/30")); // waits for the throttle
    await clock.advance(10);
    presence.drag(null);
    await clock.advance(0);
    expect(rpc.updates.map((u) => u.state)).toEqual([expect.objectContaining({ drag: expect.anything() }), {}]);
    await clock.advance(200);
    expect(rpc.updates).toHaveLength(2);
    // With an update in flight, the clear goes the moment it is answered.
    const held = deferred<PresenceUpdateResult>();
    rpc.answer = (_p, n) => (n === 3 ? held.promise : { accepted: true });
    presence.drag(trim("4/30"));
    await clock.advance(0);
    expect(rpc.updates).toHaveLength(3);
    presence.drag(null);
    await clock.advance(0);
    expect(rpc.updates).toHaveLength(3);
    held.resolve({ accepted: true });
    await clock.advance(0);
    expect(rpc.updates.map((u) => u.state).at(-1)).toEqual({});
    expect(rpc.updates).toHaveLength(4);
  });

  it("drag_naming_own_pending_edit_not_published", async () => {
    const { clock, rpc, presence, handle } = await start();
    const ops = [{ op: "item.trim", item: { pending: "t1", placeholder: "$c" }, edge: "end", delta: "1/30" }];
    presence.drag(ops);
    expect(handle().overlays.get("self")).toBe(JSON.stringify(ops));
    await clock.advance(100);
    // Drawn here; nothing of it sent, as no other client can name that entity.
    expect(rpc.updates.every((u) => u.state.drag === undefined)).toBe(true);
  });

  it("foreign_drag_becomes_overlay", async () => {
    const { clock, rpc, presence, handle, session } = await start();
    const changes = session.changes;
    rpc.stream.push(dragOf("c1", trim("1/15")));
    await clock.advance(0);
    expect(handle().drawn()).toEqual([trim("1/15")]);
    expect(session.changes).toBeGreaterThan(changes);
    expect(presence.others()).toEqual([expect.objectContaining({ sender: { kind: "device", id: "d-alice", subject: "u-alice" }, connection: "c1", sameBranch: true, stale: false, drag: "drawn" })]);
    // A new state of the same sender replaces its overlay.
    rpc.stream.push(dragOf("c1", trim("2/15")));
    await clock.advance(0);
    expect(handle().drawn()).toEqual([trim("2/15")]);
  });

  it("left_removes_overlay", async () => {
    const { clock, rpc, presence, handle } = await start();
    rpc.stream.push(dragOf("c1", trim("1/15")));
    await clock.advance(0);
    rpc.stream.push(leftOf("c1"));
    await clock.advance(0);
    expect(handle().overlays.size).toBe(0);
    expect(presence.others()).toEqual([]);
    // An empty state removes the drag and keeps the sender listed.
    rpc.stream.push(dragOf("c2", trim("1/15")));
    await clock.advance(0);
    rpc.stream.push(stateItem("c2", {}));
    await clock.advance(0);
    expect(handle().overlays.size).toBe(0);
    expect(presence.others()).toHaveLength(1);
    // Expiry: nothing heard of a sender for the TTL removes it, overlay and all.
    rpc.stream.push(dragOf("c3", trim("1/15")));
    await clock.advance(PRESENCE_TTL_MS - 1);
    expect(handle().drawn()).toEqual([trim("1/15")]);
    await clock.advance(2);
    expect(handle().overlays.size).toBe(0);
    expect(presence.others()).toEqual([]);
  });

  it("other_branch_listed_not_drawn", async () => {
    const { clock, rpc, presence, handle } = await start();
    rpc.stream.push(dragOf("c1", trim("1/15"), { branch: "br-2" }));
    const agent = { kind: "agent", id: "a1", session: "s1" };
    rpc.stream.push(stateItem("c2", { focus: { items: ["i1", "i2"], timeline: "tl" } }, { branch: "br-3", sender: agent }));
    await clock.advance(0);
    expect(handle().overlays.size).toBe(0);
    const [a, b] = presence.others();
    expect(a).toMatchObject({ connection: "c1", branch: "br-2", sameBranch: false, drag: "notDrawn" });
    expect(b).toMatchObject({ connection: "c2", sender: { kind: "agent", id: "a1", sessionId: "s1" }, branch: "br-3", focus: { items: ["i1", "i2"], timeline: "tl" } });
    expect(b!.drag).toBeUndefined();
  });

  it("unknown_item_type_skipped", async () => {
    const { clock, rpc, presence, handle } = await start();
    rpc.stream.push({ type: "cursor3d", connection: "c9", where: [1, 2, 3] });
    rpc.stream.push({ ...dragOf("c1", trim("1/15")), extra: true, presence: { ...dragOf("c1", trim("1/15")).presence, gaze: "left" } });
    await clock.advance(0);
    expect(handle().drawn()).toEqual([trim("1/15")]);
    expect(presence.others().map((o) => o.connection)).toEqual(["c1"]);
    expect(rpc.streams).toHaveLength(1);
  });

  it("playhead_sent_on_seek_not_per_frame", async () => {
    const { clock, rpc, presence } = await start();
    presence.setPlayhead({ timeline: "tl", time: "0", playing: true, rate: 1 });
    await clock.advance(0);
    expect(rpc.updates.at(-1)!.state).toEqual({ at: { generation: gen(0), rev: 5 }, timeline: "tl", playhead: { time: "0", rate: 1 } });
    // Every frame of a second of playback: nothing more is sent.
    for (let f = 1; f <= 60; f++) {
      await clock.advance(1000 / 60);
      presence.setPlayhead({ timeline: "tl", time: `${f}/60`, playing: true, rate: 1 });
    }
    await clock.advance(100);
    expect(rpc.updates).toHaveLength(1);
    // A seek is sent; so is a pause (no rate) and a rate change.
    presence.setPlayhead({ timeline: "tl", time: "10", playing: true, rate: 1 });
    await clock.advance(100);
    presence.setPlayhead({ timeline: "tl", time: "21/2", playing: false });
    await clock.advance(100);
    presence.setPlayhead({ timeline: "tl", time: "21/2", playing: true, rate: 2 });
    await clock.advance(100);
    expect(rpc.updates.slice(1).map((u) => u.state.playhead)).toEqual([{ time: "10", rate: 1 }, { time: "21/2" }, { time: "21/2", rate: 2 }]);
    presence.setPlayhead(null);
    await clock.advance(0);
    expect(rpc.updates.at(-1)!.state).toEqual({});
  });

  it("playing_playhead_extrapolated", async () => {
    const { clock, rpc, presence } = await start();
    await clock.advance(1000);
    rpc.stream.push(stateItem("c1", { seen: { generation: gen(0), rev: 5 }, timeline: "tl", playhead: { time: "2", speed: 2 } }, { age: 500 }));
    rpc.stream.push(stateItem("c2", { seen: { generation: gen(0), rev: 5 }, timeline: "tl", playhead: { time: "3/2" } }));
    await clock.advance(0);
    const [playing, paused] = presence.others();
    expect(playing!.timeline).toBe("tl");
    expect(playing!.playhead).toMatchObject({ time: "2", playing: true, rate: 2, at: 500 });
    // Anchored when the server took it (500 ms ago), on this receiver's clock.
    expect(playing!.playhead!.timeAt(1500)).toBeCloseTo(4);
    expect(paused!.playhead).toMatchObject({ time: "3/2", playing: false, rate: 0 });
    expect(paused!.playhead!.timeAt(9000)).toBeCloseTo(1.5);
  });

  it("selection_listed_not_drawn", async () => {
    const { clock, rpc, presence, handle } = await start();
    const items = [
      { kind: "item", id: "i-not-here-yet" },
      { kind: "hologram", id: "h1" },
      { kind: "track", id: "t1" },
    ];
    rpc.stream.push(stateItem("c1", { seen: { generation: gen(0), rev: 9 }, selection: items, selectionTotal: 70 }));
    await clock.advance(0);
    expect(handle().overlays.size).toBe(0);
    // Ids this receiver does not know are kept (it may be behind); a kind it does not know is skipped.
    expect(presence.others()[0]).toMatchObject({ selection: [items[0], items[2]], selectionTotal: 70 });
    // The local selection: at most 64 sent, the total beside them.
    const mine = Array.from({ length: 70 }, (_, i) => ({ kind: "item" as const, id: `i${i}` }));
    presence.setSelection(mine);
    await clock.advance(0);
    expect(rpc.updates.at(-1)!.state).toEqual({ at: { generation: gen(0), rev: 5 }, selection: mine.slice(0, 64), selectionTotal: 70 });
  });

  it("stream_end_drops_overlays_and_resubscribes", async () => {
    const { clock, rpc, presence, handle } = await start();
    rpc.stream.push(dragOf("c1", trim("1/15")));
    await clock.advance(0);
    expect(handle().overlays.size).toBe(1);
    rpc.stream.end();
    await clock.advance(0);
    expect(handle().overlays.size).toBe(0);
    expect(presence.others()).toEqual([]);
    expect(rpc.streams).toHaveLength(2);
    // A transport failure does the same; the new stream's states are drawn.
    rpc.stream.fail(new Error("socket closed"));
    await clock.advance(0);
    expect(rpc.streams).toHaveLength(3);
    rpc.stream.push(dragOf("c4", trim("1/15")));
    await clock.advance(0);
    expect(handle().drawn()).toEqual([trim("1/15")]);
    // A final refusal (no such project, no access) stops it: no presence, no loop.
    rpc.stream.fail({ code: "NOT_FOUND", message: "no such project", details: {} });
    await clock.advance(1000);
    expect(rpc.streams).toHaveLength(3);
    expect(handle().overlays.size).toBe(0);
    expect(presence.error).toMatchObject({ code: "NOT_FOUND" });
  });

  it("republishes_after_reconnect", async () => {
    const { clock, rpc, presence } = await start();
    presence.drag(trim("1/30"));
    presence.setPlayhead({ timeline: "tl", time: "1", playing: false });
    await clock.advance(100);
    const n = rpc.updates.length;
    rpc.stream.end();
    await clock.advance(0);
    expect(rpc.updates).toHaveLength(n + 1);
    expect(rpc.updates.at(-1)!.state).toEqual({ at: { generation: gen(0), rev: 5 }, timeline: "tl", playhead: { time: "1" }, drag: { branch: "main", ops: trim("1/30") } });
  });

  it("stale_generation_drag_not_drawn", async () => {
    const { clock, rpc, presence, handle, session } = await start();
    rpc.stream.push(stateItem("c1", { seen: { generation: gen(1), rev: 5 }, timeline: "tl", playhead: { time: "1" }, drag: { branch: "main", ops: trim("1/15") } }));
    await clock.advance(0);
    expect(handle().overlays.size).toBe(0);
    const [o] = presence.others();
    expect(o).toMatchObject({ connection: "c1", stale: true, drag: "notDrawn" });
    expect(o!.playhead).toBeUndefined();
    // The receiver's own re-snapshot onto that generation draws it.
    session.handle = new FakeHandle(5, 1);
    session.emit({ type: "snapshot", epoch: 2, rev: 5, reason: "rewound" });
    await clock.advance(0);
    expect(session.handle.drawn()).toEqual([trim("1/15")]);
    expect(presence.others()[0]).toMatchObject({ stale: false, drag: "drawn", playhead: { time: "1" } });
  });

  it("drag_ahead_of_receiver_waits_for_rev", async () => {
    const { clock, rpc, presence, handle, session } = await start({ rev: 5 });
    rpc.stream.push(dragOf("c1", trim("1/15"), { rev: 7 }));
    await clock.advance(0);
    expect(handle().overlays.size).toBe(0);
    expect(presence.others()[0]!.drag).toBe("waiting");
    handle().rev = 6;
    session.emit({ type: "applied", epoch: 1, rev: 6 });
    await clock.advance(0);
    expect(handle().overlays.size).toBe(0);
    handle().rev = 7;
    session.emit({ type: "applied", epoch: 1, rev: 7 });
    await clock.advance(0);
    expect(handle().drawn()).toEqual([trim("1/15")]);
    expect(presence.others()[0]!.drag).toBe("drawn");
    // A new handle (a re-snapshot) holds none of the overlays: they are set on it again.
    session.handle = new FakeHandle(7);
    session.emit({ type: "snapshot", epoch: 2, rev: 7, reason: "reconnect" });
    await clock.advance(0);
    expect(session.handle.drawn()).toEqual([trim("1/15")]);
  });

  it("two_drags_one_item_deterministic_order", async () => {
    const { clock, rpc, handle, presence } = await start();
    // Two drags that began at the same moment: by connection.
    rpc.stream.push(dragOf("c-b", trim("2/15")));
    rpc.stream.push(dragOf("c-a", trim("1/15")));
    await clock.advance(100);
    // One that began later is drawn above both, whatever its connection.
    rpc.stream.push(dragOf("c-0", trim("3/15")));
    await clock.advance(100);
    expect(handle().drawn()).toEqual([trim("1/15"), trim("2/15"), trim("3/15")]);
    // Moving a drag keeps its place: the order is by when each drag began.
    rpc.stream.push(dragOf("c-a", trim("4/15")));
    await clock.advance(100);
    expect(handle().drawn()).toEqual([trim("4/15"), trim("2/15"), trim("3/15")]);
    // The local drag is drawn last, over them all.
    presence.drag(trim("9/15"));
    expect(handle().drawn().at(-1)).toEqual(trim("9/15"));
    // One the core refuses is skipped; the rest are drawn.
    handle().refuse.add(JSON.stringify(trim("5/15")));
    rpc.stream.push(dragOf("c-b", trim("5/15")));
    await clock.advance(100);
    expect(handle().drawn()).toEqual([trim("4/15"), trim("3/15"), trim("9/15")]);
    expect(presence.others().find((o) => o.connection === "c-b")!.drag).toBe("notDrawn");
  });

  it("ninth_overlay_not_drawn", async () => {
    const { clock, rpc, presence, handle } = await start();
    for (let i = 0; i < 8; i++) {
      rpc.stream.push(dragOf(`c${i}`, trim(`${i + 1}/30`)));
      await clock.advance(10);
    }
    // The core draws 8 and one is always the local drag's: the 7 newest-started others are drawn.
    expect(handle().drawn()).toEqual(Array.from({ length: 7 }, (_, i) => trim(`${i + 2}/30`)));
    expect([...handle().overlays.keys()].sort()).toEqual(["p0", "p1", "p2", "p3", "p4", "p5", "p6"]);
    expect(presence.others().find((o) => o.connection === "c0")!.drag).toBe("notDrawn");
    // The local drag, the ninth overlay, always fits; the others do not move for it.
    presence.drag(trim("1/2"));
    expect(handle().drawn()).toEqual([...Array.from({ length: 7 }, (_, i) => trim(`${i + 2}/30`)), trim("1/2")]);
    // One of the drawn ones leaving makes room for the oldest.
    rpc.stream.push(leftOf("c3"));
    await clock.advance(0);
    expect(handle().drawn()).toEqual([trim("1/30"), trim("2/30"), trim("3/30"), trim("5/30"), trim("6/30"), trim("7/30"), trim("8/30"), trim("1/2")]);
  });

  it("close_clears_overlays_and_publishes_nothing_more", async () => {
    const { clock, rpc, presence, handle } = await start();
    presence.drag(trim("1/30"));
    rpc.stream.push(dragOf("c1", trim("1/15")));
    await clock.advance(100);
    await presence.close();
    expect(handle().overlays.size).toBe(0);
    expect(rpc.stream.isAborted).toBe(true);
    expect(rpc.updates.at(-1)!.state).toEqual({});
    const n = rpc.updates.length;
    await clock.advance(PRESENCE_REFRESH_MS * 2);
    expect(rpc.updates).toHaveLength(n);
    expect(() => presence.drag(trim("2/30"))).toThrow(expect.objectContaining({ code: "PREVIEW_SESSION_CLOSED" }));
  });
});

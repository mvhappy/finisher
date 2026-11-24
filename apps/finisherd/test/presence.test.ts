// The presence hub (arch D50, #321; plan Task 7 and the Q18 amendment), on a fake clock: one latest
// state per connection, rate and fan-out bounds, TTL, close, and what a subscriber may see.
import type { PresenceItem, PresenceSender, PresenceState } from "@finisher/contracts";
import { PRESENCE_SENDERS_MAX, PRESENCE_TTL_MS, PRESENCE_UPDATES_PER_S } from "@finisher/contracts";
import { beforeEach, describe, expect, test } from "vitest";
import { PresenceHub, type PresenceTimers } from "../src/presence.ts";

/** A clock whose timers fire only when the test moves time. */
class FakeTimers implements PresenceTimers {
  t = 1_000;
  #next = 1;
  readonly #timers = new Map<number, { at: number; f: () => void }>();
  now = () => this.t;
  set = (f: () => void, ms: number) => {
    const id = this.#next++;
    this.#timers.set(id, { at: this.t + ms, f });
    return id;
  };
  clear = (h: unknown) => void this.#timers.delete(h as number);
  advance(ms: number) {
    const end = this.t + ms;
    for (;;) {
      const due = [...this.#timers.entries()].filter(([, v]) => v.at <= end).sort((a, b) => a[1].at - b[1].at)[0];
      if (due === undefined) break;
      this.#timers.delete(due[0]);
      this.t = due[1].at;
      due[1].f();
    }
    this.t = end;
  }
}

const person = (id = "local"): PresenceSender => ({ kind: "local", id, subject: "owner" });
const at = { generation: { incarnation: "i1", n: 0 }, rev: 3 };
const view = (time = "1"): PresenceState => ({ timeline: "tl1", playhead: { time }, selection: [{ kind: "item", id: "c1" }] });

let clock: FakeTimers;
let hub: PresenceHub;
beforeEach(() => {
  clock = new FakeTimers();
  hub = new PresenceHub(clock);
});

/** A subscriber that records what it takes each time it is woken. */
function watcher(projectId = "p1", sees: (branch: string) => boolean = () => true, self?: string) {
  const got: PresenceItem[] = [];
  let wakes = 0;
  const sub = hub.subscribe(projectId, sees, () => void wakes++, self);
  return {
    sub,
    got,
    get wakes() {
      return wakes;
    },
    /** Takes what is sendable now. */
    take() {
      const items = sub.take();
      got.push(...items);
      return items;
    },
  };
}

const update = (conn: string, state: PresenceState, o: { project?: string; branch?: string; sender?: PresenceSender } = {}) =>
  hub.update({ key: conn, projectId: o.project ?? "p1", sender: o.sender ?? person(), branch: o.branch ?? "b-main", state });

describe("states", () => {
  test("latest_wins_per_connection", () => {
    expect(update("ws:1", view("1"))).toEqual({ accepted: true });
    expect(update("ws:1", view("2"))).toEqual({ accepted: true });
    const w = watcher();
    const items = w.take();
    expect(items).toHaveLength(1);
    expect(items[0]).toMatchObject({ type: "state", state: { playhead: { time: "2" } } });
  });

  test("subscriber_gets_current_then_changes", () => {
    update("ws:1", view("1"));
    const w = watcher();
    expect(w.take().map((i) => i.type)).toEqual(["state"]);
    clock.advance(100);
    update("ws:2", view("5"), { sender: person("other") });
    expect(w.wakes).toBeGreaterThan(0);
    expect(w.take()).toMatchObject([{ type: "state", sender: { id: "other" }, state: { playhead: { time: "5" } } }]);
  });

  test("no_gap_between_initial_states_and_changes", () => {
    update("ws:1", view("1"));
    const w = watcher();
    // A change before the first take replaces the initial state: one item, the latest.
    update("ws:1", view("2"));
    expect(w.take()).toMatchObject([{ type: "state", state: { playhead: { time: "2" } } }]);
  });

  test("two_windows_one_person_are_two_senders", () => {
    update("ws:1", view("1"));
    update("ws:2", view("2"));
    const items = watcher().take();
    expect(items).toHaveLength(2);
    const conns = new Set(items.map((i) => (i as { connection: string }).connection));
    expect(conns.size).toBe(2);
    // The connection id is the hub's own, never the transport's.
    for (const c of conns) expect(c).not.toMatch(/ws:/);
  });

  test("own_state_not_echoed", () => {
    update("ws:1", view("1"));
    update("ws:2", view("2"));
    const me = watcher("p1", () => true, "ws:1");
    // The initial states: only the other connection's.
    expect(me.take()).toMatchObject([{ type: "state", state: { playhead: { time: "2" } } }]);
    update("ws:1", view("3"));
    update("ws:1", {});
    expect(me.take()).toEqual([]);
    clock.advance(1_000);
    update("ws:2", view("4"));
    expect(me.take()).toMatchObject([{ type: "state", state: { playhead: { time: "4" } } }]);
  });

  test("empty_state_clears", () => {
    update("ws:1", view());
    const w = watcher();
    w.take();
    expect(update("ws:1", {})).toEqual({ accepted: true });
    clock.advance(100);
    expect(w.take()).toMatchObject([{ type: "left", sender: { id: "local" } }]);
    expect(watcher().take()).toEqual([]);
  });

  test("two_projects_do_not_see_each_other", () => {
    update("ws:1", view(), { project: "p1" });
    update("ws:2", view(), { project: "p2" });
    expect(watcher("p1").take()).toHaveLength(1);
    expect(watcher("p3").take()).toEqual([]);
  });
});

describe("rate and loss", () => {
  test("update_rate_limited_not_queued", () => {
    for (let i = 0; i < PRESENCE_UPDATES_PER_S; i++) expect(update("ws:1", view(String(i)))).toEqual({ accepted: true });
    expect(update("ws:1", view("99"))).toEqual({ accepted: false, reason: "rate" });
    // Not queued: the refused state never shows.
    expect(watcher().take()).toMatchObject([{ state: { playhead: { time: String(PRESENCE_UPDATES_PER_S - 1) } } }]);
    // Tokens come back with time; another connection has its own bucket.
    expect(update("ws:2", view())).toEqual({ accepted: true });
    clock.advance(1_000);
    expect(update("ws:1", view("100"))).toEqual({ accepted: true });
  });

  test("update_rate_is_per_connection_across_projects", () => {
    for (let i = 0; i < PRESENCE_UPDATES_PER_S; i++) {
      expect(update("ws:1", view(String(i)), { project: i % 2 === 0 ? "p1" : "p2" })).toEqual({ accepted: true });
    }
    expect(update("ws:1", view("99"), { project: "p3" })).toEqual({ accepted: false, reason: "rate" });
    // A closed connection's bucket is forgotten with it.
    hub.closeConnection("ws:1");
    expect(update("ws:1", view("100"), { project: "p3" })).toEqual({ accepted: true });
  });

  test("fanout_coalesced_per_sender", () => {
    const w = watcher();
    update("ws:1", view("1"));
    expect(w.take()).toHaveLength(1);
    // Within 50 ms of the last send: held, and replaced by later states.
    update("ws:1", view("2"));
    update("ws:1", view("3"));
    expect(w.take()).toEqual([]);
    clock.advance(50);
    expect(w.take()).toMatchObject([{ state: { playhead: { time: "3" } } }]);
    // Another sender is not held by the first one's sends.
    update("ws:2", view("7"), { sender: person("b") });
    expect(w.take()).toMatchObject([{ sender: { id: "b" } }]);
  });

  test("slow_subscriber_skips_never_ends", () => {
    const w = watcher();
    for (let i = 0; i < 200; i++) {
      clock.advance(40);
      update(`ws:${i % 3}`, view(String(i)));
    }
    // It never took anything: one state per sender is all it holds.
    const items = w.take();
    expect(items).toHaveLength(3);
    expect(w.sub.closed).toBe(false);
  });

  test("slow_subscriber_still_gets_left", () => {
    const w = watcher();
    update("ws:1", view("1"));
    w.take();
    update("ws:1", view("2"));
    hub.closeConnection("ws:1");
    update("ws:2", view("3"), { sender: person("b") });
    clock.advance(100);
    const items = w.take();
    expect(items.find((i) => i.type === "left")).toMatchObject({ type: "left", sender: { id: "local" } });
  });

  test("sender_cap", () => {
    for (let i = 0; i < PRESENCE_SENDERS_MAX; i++) expect(update(`ws:${i}`, view())).toEqual({ accepted: true });
    expect(update("ws:x", view())).toEqual({ accepted: false, reason: "full" });
    // A tracked sender still updates; another project has its own cap.
    expect(update("ws:0", view("2"))).toEqual({ accepted: true });
    expect(update("ws:x", view(), { project: "p2" })).toEqual({ accepted: true });
  });
});

describe("lifetime", () => {
  test("expires_after_ttl", () => {
    update("ws:1", view());
    const w = watcher();
    w.take();
    clock.advance(PRESENCE_TTL_MS - 1);
    expect(w.take()).toEqual([]);
    clock.advance(1);
    expect(w.take()).toMatchObject([{ type: "left" }]);
    expect(watcher().take()).toEqual([]);
  });

  test("refresh_extends_ttl", () => {
    update("ws:1", view());
    clock.advance(PRESENCE_TTL_MS - 100);
    update("ws:1", view());
    clock.advance(PRESENCE_TTL_MS - 100);
    expect(watcher().take()).toHaveLength(1);
  });

  test("close_emits_left", () => {
    update("ws:1", view(), { project: "p1" });
    update("ws:1", view(), { project: "p2" });
    const w1 = watcher("p1");
    const w2 = watcher("p2");
    w1.take();
    w2.take();
    hub.closeConnection("ws:1");
    clock.advance(100);
    expect(w1.take()).toMatchObject([{ type: "left" }]);
    expect(w2.take()).toMatchObject([{ type: "left" }]);
    // Another transport's connection of the same number is another key.
    update("pipe:1", view());
    hub.closeConnection("ws:1");
    expect(watcher().take()).toHaveLength(1);
  });

  test("unsubscribed_watcher_is_forgotten", () => {
    const w = watcher();
    w.sub.close();
    update("ws:1", view());
    expect(w.wakes).toBe(0);
    expect(hub.subscribers("p1")).toBe(0);
  });
});

describe("age", () => {
  test("item_carries_age", () => {
    const w = watcher();
    update("ws:1", view());
    clock.advance(30);
    expect(w.take()).toMatchObject([{ type: "state", age: 30 }]);
  });

  test("initial_state_age_counts_from_accept", () => {
    update("ws:1", view());
    clock.advance(2_500);
    expect(watcher().take()).toMatchObject([{ type: "state", age: 2_500 }]);
  });
});

describe("visibility", () => {
  test("playhead_and_selection_reach_branch_readers_only", () => {
    update("ws:1", view(), { branch: "b-secret" });
    update("ws:2", view(), { branch: "b-main", sender: person("b") });
    const reader = watcher("p1", (b) => b !== "b-secret");
    expect(reader.take()).toMatchObject([{ sender: { id: "b" }, branch: "b-main" }]);
    const all = watcher();
    expect(all.take()).toHaveLength(2);
  });

  test("subscriber_without_branch_read_sees_no_playhead", () => {
    const w = watcher("p1", (b) => b === "b-main");
    update("ws:1", view(), { branch: "b-main" });
    expect(w.take()).toHaveLength(1);
    // The sender moves to a branch the subscriber may not read: it is gone to it, nothing more.
    clock.advance(100);
    update("ws:1", view("9"), { branch: "b-secret" });
    clock.advance(100);
    expect(w.take()).toMatchObject([{ type: "left" }]);
    update("ws:1", view("10"), { branch: "b-secret" });
    hub.closeConnection("ws:1");
    clock.advance(100);
    expect(w.take()).toEqual([]);
    expect(JSON.stringify(w.got)).not.toContain('"9"');
  });

  test("stale_generation_state_is_tagged", () => {
    // The hub passes `at` through untouched; a receiver compares it with its own generation.
    update("ws:1", { ...view(), at: { generation: { incarnation: "i0", n: 7 }, rev: 2 } });
    expect(watcher().take()).toMatchObject([{ state: { at: { generation: { incarnation: "i0", n: 7 }, rev: 2 } } }]);
  });

  test("drag_state_passes_whole", () => {
    const drag = { branch: "main", ops: [{ op: "item.move", id: "c1", by: "1/2" }] };
    update("ws:1", { at, drag });
    expect(watcher().take()).toMatchObject([{ state: { at, drag } }]);
  });
});

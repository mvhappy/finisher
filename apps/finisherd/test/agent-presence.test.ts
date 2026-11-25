// Which agent is working where (arch D50, #321; plan Task 8 and its review fixes, the Q18
// amendment): the server authors an agent session's presence from its run state and its latest
// committed record. Commits and runs are driven directly here (a fake clock); the runtime's own
// transitions (`observeRuns`) are driven by the fake harness below.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, PresenceItem, Principal, Session } from "@finisher/contracts";
import { PRESENCE_FOCUS_MAX, PRESENCE_REFRESH_MS, PRESENCE_TTL_MS } from "@finisher/contracts";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { AgentPresence, withAgentPresence } from "../src/agent/presence.ts";
import { manualClock, systemIds } from "../src/agent/clock.ts";
import { FakeAdapter, type FakeScript } from "../src/agent/fake.ts";
import { AgentStore } from "../src/agent/store.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { PresenceHub } from "../src/presence.ts";
import { FakeTimers } from "./support/presence-timers.ts";
import { makeRuntime, META, PEOPLE } from "./support/runtime-doubles.ts";

type Change = { readonly kind: string; readonly id: string; readonly track?: string; readonly timeline?: string };

/** A committed record on `branch` whose diff names `changes` (the fields presence reads). */
const record = (rev: number, branch: string, changes: ReadonlyArray<Change>) => ({
  rev,
  tx: { txId: `tx${rev}`, author: "agent:editor-1", branch, baseRev: rev - 1, schemaVersion: 10, ops: [] },
  diff: { changes: changes.map((c) => ({ change: "updated", op: 0, ...c })), shifts: [] },
  bindings: {},
});

const item = (id: string, track = "t1"): Change => ({ kind: "item", id, track });
const agent = (sessionId: string): Principal => ({ kind: "agent", id: sessionId, projects: ["p1"] }) as unknown as Principal;
const person: Principal = { kind: "local", id: "local", subject: "owner", projects: "*" } as unknown as Principal;

let timers: FakeTimers;
let hub: PresenceHub;
/** Per session: its project and default branch; `status` drives `isLive`. */
let sessions: Map<string, { projectId: string; defaultBranch: string; status: Session["status"] }>;
/** Per branch: track id to timeline id (the head's, as `tracksOf` reads it). */
let tracks: Map<string, Map<string, string>>;
let trackReads: number;
let presence: AgentPresence;

beforeEach(() => {
  timers = new FakeTimers();
  hub = new PresenceHub(timers);
  sessions = new Map([["s1", { projectId: "p1", defaultBranch: "br1", status: "running" }]]);
  tracks = new Map([
    [
      "br1",
      new Map([
        ["t1", "tl1"],
        ["t2", "tl1"],
        ["t3", "tl2"],
      ]),
    ],
  ]);
  trackReads = 0;
  presence = new AgentPresence({
    hub,
    timers,
    sessions: {
      get: (id) => (sessions.has(id) ? ({ id, projectId: sessions.get(id)!.projectId, status: sessions.get(id)!.status } as Session) : undefined),
      defaultBranch: (id) => sessions.get(id)!.defaultBranch,
    },
    resolveBranch: async (_projectId, ref) => ref,
    tracksOf: async (_projectId, branch) => {
      trackReads++;
      return tracks.get(branch) ?? new Map();
    },
  });
});

/** A subscriber of project `p1` that sees every branch. */
function watcher() {
  const got: PresenceItem[] = [];
  const sub = hub.subscribe("p1", () => true, () => {});
  return {
    got,
    take() {
      const items = sub.take();
      got.push(...items);
      return items;
    },
  };
}

const session = (id = "s1") => ({ id, projectId: sessions.get(id)!.projectId, status: sessions.get(id)!.status }) as Session;

/** Starts run `runId` of `s1` and lets its first state through. */
async function started(runId = "r1") {
  presence.runChanged(session(), runId);
  await presence.settled();
}

/** The chain's after stage for `principal`'s write that answered `result`. */
async function commit(principal: Principal, result: unknown, tag = "tx.commit") {
  const hooks = withAgentPresence({}, presence);
  await Effect.runPromise(hooks.after!(tag as never, principal, {}, result, undefined));
  await presence.settled();
}

const states = (items: ReadonlyArray<PresenceItem>) => items.filter((i) => i.type === "state");

describe("agent presence", () => {
  test("no_focus_before_first_commit", async () => {
    const w = watcher();
    await started();
    const [s] = states(w.take());
    expect(s).toMatchObject({ type: "state", sender: { kind: "agent", id: "s1", sessionId: "s1" }, branch: "br1" });
    // "Working, nowhere yet": a focus that names nothing.
    expect(s?.type === "state" && s.state).toEqual({ focus: {} });
  });

  test("agent_commit_sets_focus", async () => {
    const w = watcher();
    await started();
    w.take();
    timers.advance(1000);
    await commit(agent("s1"), record(4, "br1", [item("c1", "t1"), item("c2", "t2"), { kind: "asset", id: "a1" }]));
    const last = states(w.take()).at(-1);
    expect(last).toMatchObject({ branch: "br1", state: { focus: { items: ["c1", "c2"], timeline: "tl1" } } });
  });

  test("focus_items_name_an_effects_item_once", async () => {
    const w = watcher();
    await started();
    timers.advance(1000);
    await commit(agent("s1"), record(4, "br1", [item("c1"), { kind: "effect", id: "c1/fx1", track: "t1" }, { kind: "effect", id: "c2/fx1", track: "t1" }]));
    expect(states(w.take()).at(-1)).toMatchObject({ state: { focus: { items: ["c1", "c2"], timeline: "tl1" } } });
  });

  test("focus_capped_at_16", async () => {
    const w = watcher();
    await started();
    timers.advance(1000);
    const many = Array.from({ length: PRESENCE_FOCUS_MAX + 5 }, (_, i) => item(`c${i}`));
    await commit(agent("s1"), record(4, "br1", many));
    const last = states(w.take()).at(-1)!;
    const focus = last.type === "state" ? last.state.focus : undefined;
    expect(focus?.items).toHaveLength(PRESENCE_FOCUS_MAX);
    expect(focus?.items?.[0]).toBe("c0");
  });

  test("latest_record_of_a_write_sets_focus", async () => {
    const w = watcher();
    await started();
    timers.advance(1000);
    // A merge's report: several records; the latest (highest rev) is the focus.
    await commit(agent("s1"), { committed: [record(6, "br1", [item("c9")]), record(5, "br1", [item("c1")])] }, "history.merge");
    expect(states(w.take()).at(-1)).toMatchObject({ state: { focus: { items: ["c9"] } } });
  });

  test("focus_timeline_omitted_across_timelines", async () => {
    const w = watcher();
    await started();
    timers.advance(1000);
    await commit(agent("s1"), record(4, "br1", [item("c1", "t1"), item("c7", "t3")]));
    const last = states(w.take()).at(-1)!;
    expect(last.type === "state" && last.state.focus).toEqual({ items: ["c1", "c7"] });
  });

  test("focus_timeline_omitted_when_a_track_does_not_resolve", async () => {
    const w = watcher();
    await started();
    timers.advance(1000);
    await commit(agent("s1"), record(4, "br1", [item("c1", "t1"), item("c8", "gone")]));
    const last = states(w.take()).at(-1)!;
    expect(last.type === "state" && last.state.focus).toEqual({ items: ["c1", "c8"] });
  });

  test("asset_only_commit_has_no_focus", async () => {
    const w = watcher();
    await started();
    timers.advance(1000);
    await commit(agent("s1"), record(4, "br1", [item("c1")]));
    timers.advance(1000);
    await commit(agent("s1"), record(5, "br1", [{ kind: "asset", id: "a1" }, { kind: "bin", id: "b1" }]));
    const last = states(w.take()).at(-1)!;
    expect(last.type === "state" && last.state).toEqual({ focus: {} });
  });

  test("agent_state_has_no_playhead_or_selection", async () => {
    const w = watcher();
    await started();
    timers.advance(1000);
    await commit(agent("s1"), record(4, "br1", [item("c1")]));
    for (const s of states(w.take())) {
      expect(s.type === "state" && Object.keys(s.state)).toEqual(["focus"]);
    }
  });

  test("commit_branch_is_the_states_branch", async () => {
    const w = watcher();
    await started();
    timers.advance(1000);
    tracks.set("br2", new Map([["t1", "tl5"]]));
    await commit(agent("s1"), record(2, "br2", [item("c1")]));
    expect(states(w.take()).at(-1)).toMatchObject({ branch: "br2", state: { focus: { items: ["c1"], timeline: "tl5" } } });
  });

  test("timeline_resolved_at_most_twice_a_second", async () => {
    const w = watcher();
    await started();
    for (let rev = 4; rev < 14; rev++) await commit(agent("s1"), record(rev, "br1", [item(`c${rev}`)]));
    expect(trackReads).toBeLessThanOrEqual(1);
    timers.advance(500);
    await presence.settled();
    expect(trackReads).toBeLessThanOrEqual(2);
    timers.advance(100);
    w.take();
    const last = states(w.got).at(-1)!;
    // The latest commit's focus wins, its timeline resolved once the throttle allowed.
    expect(last.type === "state" && last.state.focus).toEqual({ items: ["c13"], timeline: "tl1" });
  });

  test("person_commit_sets_nothing", async () => {
    const w = watcher();
    await commit(person, record(4, "br1", [item("c1")]));
    expect(w.take()).toEqual([]);
  });

  test("person_commit_on_agent_branch_sets_nothing", async () => {
    const w = watcher();
    await started();
    w.take();
    timers.advance(1000);
    await commit(person, record(4, "br1", [item("c1")]));
    expect(states(w.take())).toEqual([]);
  });

  test("read_of_a_record_sets_nothing", async () => {
    // `tx.get` (`fin log <txId>`, an echo lookup) answers a CommittedTx too: a read, not a write.
    const w = watcher();
    await started();
    w.take();
    timers.advance(1000);
    await commit(agent("s1"), record(4, "main", [item("c9")]), "tx.get");
    expect(states(w.take())).toEqual([]);
  });

  test("commit_outside_a_run_sets_nothing", async () => {
    const w = watcher();
    await commit(agent("s1"), record(4, "br1", [item("c1")]));
    expect(w.take()).toEqual([]);
  });

  test("dry_run_sets_nothing", async () => {
    const w = watcher();
    await started();
    w.take();
    timers.advance(1000);
    await commit(agent("s1"), { ...record(4, "br1", [item("c1")]), dryRun: true });
    expect(states(w.take())).toEqual([]);
  });

  test("refreshed_while_run_is_live", async () => {
    const w = watcher();
    await started();
    w.take();
    // Three TTLs later the state is still held: refreshed every PRESENCE_REFRESH_MS.
    for (let t = 0; t < 3 * PRESENCE_TTL_MS; t += PRESENCE_REFRESH_MS) timers.advance(PRESENCE_REFRESH_MS);
    const got = w.take();
    expect(got.filter((i) => i.type === "left")).toEqual([]);
    const fresh = watcher().take();
    expect(fresh).toHaveLength(1);
    expect(fresh[0]!.type === "state" && fresh[0]!.age).toBeLessThan(PRESENCE_REFRESH_MS);
  });

  test("run_end_emits_left", async () => {
    const w = watcher();
    await started();
    w.take();
    sessions.get("s1")!.status = "idle";
    presence.runChanged(session(), null);
    await presence.settled();
    timers.advance(100);
    expect(w.take()).toEqual([{ type: "left", sender: { kind: "agent", id: "s1", sessionId: "s1" }, connection: expect.any(String) }]);
    // Nothing is refreshed after the end.
    timers.advance(3 * PRESENCE_TTL_MS);
    expect(watcher().take()).toEqual([]);
  });

  test("a_new_run_starts_without_focus", async () => {
    const w = watcher();
    await started("r1");
    timers.advance(1000);
    await commit(agent("s1"), record(4, "br1", [item("c1")]));
    presence.runChanged(session(), null);
    await started("r2");
    timers.advance(100);
    const last = states(w.take()).at(-1)!;
    expect(last.type === "state" && last.state).toEqual({ focus: {} });
  });

  test("agent_key_apart_from_connections", async () => {
    const w = watcher();
    await started();
    w.take();
    // No server connection's close reaches a session's state.
    hub.closeConnection("ws:1");
    hub.closeConnection("agent:s1");
    hub.closeConnection("s1");
    timers.advance(100);
    expect(w.take()).toEqual([]);
    // A subscriber is never the session (its `self` is a connection key).
    const other = hub.subscribe("p1", () => true, () => {}, "ws:1");
    expect(other.take()).toHaveLength(1);
  });
});

describe("agent presence from the runtime's transitions", () => {
  let dir: string;
  let control: ControlStore;
  let store: AgentStore;
  const cleanups: (() => Promise<void>)[] = [];
  const run = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(e);
  const tool: FakeScript = {
    name: "tool",
    turns: [
      [
        { emit: [{ type: "toolStarted", providerId: "call_1", tool: "fin", input: { argv: ["item", "trim", "c1", "--end", "-1"] } }] },
        { awaitTool: "call_1" },
        { emit: [{ type: "message", role: "assistant", blocks: [{ type: "text", text: "Trimmed." }] }] },
      ],
    ],
  } as unknown as FakeScript;

  beforeEach(() => {
    dir = mkdtempSync(join(tmpdir(), "agent-presence-"));
    const clock = manualClock(Date.now());
    control = openControlStore(dir, { serverId: "sid", checkpoint: false });
    store = new AgentStore(control, dir, clock, systemIds(clock));
  });

  afterEach(async () => {
    for (const c of cleanups.splice(0)) await c();
    await control.close();
    rmSync(dir, { recursive: true, force: true });
  });

  async function until(f: () => boolean, what: string) {
    const t0 = Date.now();
    while (!f()) {
      if (Date.now() - t0 > 5000) throw new Error(`timed out waiting for ${what}`);
      await new Promise((r) => setTimeout(r, 5));
    }
  }

  async function live() {
    const h = makeRuntime({ store, control }, FakeAdapter([tool]));
    cleanups.push(() => h.runtime.close());
    const p = new AgentPresence({ hub, timers, sessions: { get: (id) => store.get(id), defaultBranch: (id) => store.state(id).defaultBranch }, resolveBranch: async (_p, ref) => ref, tracksOf: async () => new Map() });
    h.runtime.observeRuns((s, runId) => p.runChanged(s, runId));
    await h.runtime.boot();
    h.tool.hold = true;
    const w = hub.subscribe("P1", () => true, () => {});
    const { session } = await run(h.runtime.start({ projectId: "P1", prompt: "trim" }, PEOPLE, META));
    await until(() => h.tool.waiting().length === 1, "the tool running");
    await p.settled();
    return { h, p, w, session };
  }

  test("run_start_shows_the_session_on_its_branch", async () => {
    const { w, session } = await live();
    expect(w.take()).toEqual([expect.objectContaining({ type: "state", sender: { kind: "agent", id: session.id, sessionId: session.id }, branch: "br1", state: { focus: {} } })]);
  });

  test("runtime_run_end_emits_left", async () => {
    const { h, p, w, session } = await live();
    w.take();
    h.tool.hold = false;
    h.tool.release();
    await until(() => store.get(session.id)!.status === "idle", "idle");
    await p.settled();
    timers.advance(100);
    expect(w.take()).toEqual([expect.objectContaining({ type: "left", sender: expect.objectContaining({ sessionId: session.id }) })]);
  });

  test("interrupted_run_emits_left", async () => {
    const { h, p, w, session } = await live();
    w.take();
    await run(h.runtime.interrupt(session.id, PEOPLE));
    await p.settled();
    timers.advance(100);
    expect(w.take()).toEqual([expect.objectContaining({ type: "left", sender: expect.objectContaining({ sessionId: session.id }) })]);
    h.tool.release();
  });
});

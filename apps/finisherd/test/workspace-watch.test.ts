// `workspace.watch`, the drafts bin (plan 7G Task 12, Decision 14), over the real confined scan
// and a real `control.db`: the snapshot, the events a change makes after the quiet period, the
// poll of a network root, the 4,096 cap. The chain (people only) and the project's close are
// `workspace-watch-server.test.ts`'s.
import { appendFileSync, mkdirSync, mkdtempSync, realpathSync, rmSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, Principal, Session, WorkspaceWatchEvent } from "@finisher/contracts";
import { blake3Hex } from "@finisher/fin-node";
import { Cause, Effect, Fiber, Queue, Stream } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { manualClock, systemIds } from "../src/agent/clock.ts";
import { AgentStore } from "../src/agent/store.ts";
import { GcLists } from "../src/agent/workspace/gc.ts";
import { WATCH_POLL_MS, type WatchDeps, type WatchTimers, workspaceWatch } from "../src/agent/workspace/watch.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { LOCAL } from "../src/principal.ts";
import { trustRoot } from "../src/project-root.ts";

const P = "01PROJECT00000000000000000P";

let work: string;
let dir: string;
let control: ControlStore;
let store: AgentStore;
let heads: Set<string>;
let storage: string;
let pushCommit: () => void;
let closeCommits: () => void;
let deps: WatchDeps;
let seen: WorkspaceWatchEvent[];
let fiber: Fiber.Fiber<unknown, FinError> | undefined;
let ended: FinError | "done" | undefined;
let timers: Fake;

/** Timers a test fires by hand. */
class Fake implements WatchTimers {
  readonly pending = new Map<number, { ms: number; f: () => void; repeat: boolean }>();
  readonly armed: number[] = [];
  #n = 0;
  after(ms: number, f: () => void) {
    const id = this.#n++;
    this.armed.push(ms);
    this.pending.set(id, { ms, f, repeat: false });
    return () => void this.pending.delete(id);
  }
  every(ms: number, f: () => void) {
    const id = this.#n++;
    this.armed.push(ms);
    this.pending.set(id, { ms, f, repeat: true });
    return () => void this.pending.delete(id);
  }
  /** Runs every pending timer once. */
  fire() {
    for (const [id, t] of [...this.pending]) {
      if (!t.repeat) this.pending.delete(id);
      t.f();
    }
  }
}

const write = (rel: string, bytes: string | Buffer = rel) => {
  const p = join(dir, rel);
  mkdirSync(join(p, ".."), { recursive: true });
  writeFileSync(p, bytes);
};
const waitFor = async (f: () => boolean, ms = 5000) => {
  const until = Date.now() + ms;
  while (!f()) {
    if (Date.now() > until) throw new Error(`timed out; saw ${JSON.stringify(seen.map((e) => e.type))}`);
    await new Promise((r) => setTimeout(r, 10));
  }
};
const settle = () => new Promise((r) => setTimeout(r, 150));
const types = () => seen.map((e) => (e.type === "snapshot" ? "snapshot" : `${e.type}:${e.file.path}`));

/** Starts the watch as the principal `p` and collects what it sends. */
function start(p: Principal = LOCAL) {
  ended = undefined;
  fiber = Effect.runFork(
    Stream.runForEach(workspaceWatch(deps, p, P), (e) => Effect.sync(() => void seen.push(e))).pipe(
      Effect.matchCause({
        onFailure: (c) => void (ended = (Cause.squash(c) as FinError) ?? "done"),
        onSuccess: () => void (ended = "done"),
      }),
    ),
  );
}

beforeAll(() => {
  work = realpathSync(mkdtempSync(join(tmpdir(), "fin-ws-watch-")));
});
afterAll(() => {
  rmSync(work, { recursive: true, force: true });
});
beforeEach(() => {
  dir = mkdtempSync(join(work, "P-"));
  const sd = mkdtempSync(join(work, "sd-"));
  const clock = manualClock(Date.now());
  control = openControlStore(sd, { serverId: "sid", checkpoint: false });
  store = new AgentStore(control, sd, clock, systemIds(clock));
  heads = new Set();
  storage = "local";
  seen = [];
  timers = new Fake();
  // The commit stream: a test pushes a commit, or closes it as a project's close does.
  const commits = Stream.callback<unknown, FinError>((q) =>
    Effect.sync(() => {
      pushCommit = () => void Queue.offerUnsafe(q, 1);
      closeCommits = () => void Queue.failCauseUnsafe(q, Cause.fail({ code: "ENGINE_CLOSED" } as unknown as FinError));
    }),
  );
  deps = {
    rootOf: () => trustRoot(dir),
    session: (id) => ({ id, projectId: P, status: "ended" }) as Session,
    defaultBranchOf: () => "main",
    placements: store.placements,
    lock: store.placements.lock,
    headPaths: () => Effect.succeed(heads),
    committedPaths: () => Effect.succeed(new Set()),
    now: Date.now,
    lists: new GcLists(),
    storageOf: () => Effect.succeed(storage),
    commits: () => commits,
    watchTiming: { quietMs: 40 },
  } as WatchDeps;
});
afterEach(async () => {
  if (fiber !== undefined) await Effect.runPromise(Fiber.interrupt(fiber));
  fiber = undefined;
  await control.close();
});

describe("the drafts bin", () => {
  test("snapshot_then_events: the unregistered files, then added, changed, removed and registered", async () => {
    write("workspace/S1/a.png", "a");
    write("workspace/S1/reg.png", "REG");
    // A placed copy of `reg.png`'s bytes that the main branch references: it is not a draft.
    write("assets/reg-0123456789abcdef.png", "REG");
    store.placements.record({ projectId: P, path: "assets/reg-0123456789abcdef.png", blake3: blake3Hex(Buffer.from("REG")), at: 1 });
    heads.add("assets/reg-0123456789abcdef.png");
    start();
    await waitFor(() => seen.length === 1);
    expect(seen[0]).toMatchObject({ type: "snapshot", truncated: false, files: [{ path: "workspace/S1/a.png", registered: false, size: 1 }] });
    // Create.
    write("workspace/S1/b.png", "b");
    await waitFor(() => types().includes("added:workspace/S1/b.png"));
    // Change.
    writeFileSync(join(dir, "workspace/S1/b.png"), "bbbb");
    await waitFor(() => types().includes("changed:workspace/S1/b.png"));
    expect(seen.at(-1)).toMatchObject({ file: { size: 4 } });
    // Delete.
    unlinkSync(join(dir, "workspace/S1/a.png"));
    await waitFor(() => types().includes("removed:workspace/S1/a.png"));
    // Registered: an asset copy of `b.png` is committed on the main branch.
    write("assets/b-1111111111111111.png", "bbbb");
    store.placements.record({ projectId: P, path: "assets/b-1111111111111111.png", blake3: blake3Hex(Buffer.from("bbbb")), at: 2 });
    heads.add("assets/b-1111111111111111.png");
    pushCommit();
    await waitFor(() => types().includes("registered:workspace/S1/b.png"));
    expect(seen.at(-1)).toMatchObject({ file: { registered: true } });
    expect(types()).toEqual(["snapshot", "added:workspace/S1/b.png", "changed:workspace/S1/b.png", "removed:workspace/S1/a.png", "registered:workspace/S1/b.png"]);
  });

  test("quiet_period_coalesces: ten writes in a second are one changed, after the quiet period", async () => {
    write("workspace/S1/a.png", "a");
    deps = { ...deps, watchTiming: { quietMs: 2000, timers } };
    start();
    await waitFor(() => seen.length === 1);
    for (let i = 0; i < 10; i++) {
      appendFileSync(join(dir, "workspace/S1/a.png"), "x");
      await new Promise((r) => setTimeout(r, 20));
    }
    await waitFor(() => timers.pending.size === 1);
    await settle();
    // Each event moved the one timer; nothing was reported while it ran.
    expect(timers.pending.size).toBe(1);
    expect(timers.armed.every((ms) => ms === 2000)).toBe(true);
    expect(seen).toHaveLength(1);
    timers.fire();
    await waitFor(() => seen.length === 2);
    await settle();
    expect(types()).toEqual(["snapshot", "changed:workspace/S1/a.png"]);
    expect(seen[1]).toMatchObject({ file: { size: 11 } });
  });

  test("network_root_polls: no watcher, a poll every 10 s", async () => {
    storage = "network";
    write("workspace/S1/a.png", "a");
    deps = { ...deps, watchTiming: { timers } };
    start();
    await waitFor(() => seen.length === 1);
    expect(timers.armed).toEqual([WATCH_POLL_MS]);
    expect(WATCH_POLL_MS).toBe(10_000);
    // A write is not noticed by any watcher: no quiet timer is armed, nothing is sent.
    write("workspace/S1/b.png", "b");
    await settle();
    expect(timers.armed).toEqual([WATCH_POLL_MS]);
    expect(seen).toHaveLength(1);
    // The next poll finds it.
    timers.fire();
    await waitFor(() => seen.length === 2);
    expect(types()).toEqual(["snapshot", "added:workspace/S1/b.png"]);
    // Another poll with nothing new says nothing; a sync root polls too.
    timers.fire();
    await settle();
    expect(seen).toHaveLength(2);
  });

  test("a sync root polls as a network root does", async () => {
    storage = "sync:dropbox";
    deps = { ...deps, watchTiming: { timers } };
    start();
    await waitFor(() => seen.length === 1);
    expect(timers.armed).toEqual([WATCH_POLL_MS]);
  });

  test("snapshot_truncates_at_4096: the cap, then a refresh reports no removal it cannot know", async () => {
    for (let i = 0; i < 4100; i++) write(`workspace/S1/f${String(i).padStart(4, "0")}.txt`, "x");
    deps = { ...deps, watchTiming: { timers, native: false } };
    start();
    await waitFor(() => seen.length === 1, 20_000);
    const snap = seen[0] as Extract<WorkspaceWatchEvent, { type: "snapshot" }>;
    expect(snap.files).toHaveLength(4096);
    expect(snap.truncated).toBe(true);
    // A file inside the window goes: still reported as removed? No: a truncated scan reports none.
    unlinkSync(join(dir, "workspace/S1/f0000.txt"));
    timers.fire();
    await settle();
    await settle();
    expect(seen.filter((e) => e.type === "removed")).toEqual([]);
  }, 60_000);
});

describe("the stream's ending", () => {
  test("the stream ends with the commit stream (a project's close)", async () => {
    start();
    await waitFor(() => seen.length === 1);
    closeCommits();
    await waitFor(() => ended !== undefined);
    expect(ended).toMatchObject({ code: "ENGINE_CLOSED" });
  });
});

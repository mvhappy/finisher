// `workspace.watch`, the drafts bin (plan 7G Task 12, Decision 14), over the real confined scan
// and a real `control.db`: the snapshot, the events a change makes after the quiet period, the
// poll of a network root, the 4,096 cap, the triggers (max wait, a removed or late folder, links,
// commits), the buffer and the finalizer. The chain (people only) and the project's close are
// `workspace-watch-server.test.ts`'s.
import { appendFileSync, mkdirSync, mkdtempSync, realpathSync, renameSync, rmSync, symlinkSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, Principal, Session, WorkspaceWatchEvent } from "@finisher/contracts";
import { blake3Hex } from "@finisher/fin-node";
import { Cause, Effect, Fiber, Queue, Stream } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test, vi } from "vitest";
import { manualClock, systemIds } from "../src/agent/clock.ts";
import { AgentStore } from "../src/agent/store.ts";
import { GcLists } from "../src/agent/workspace/gc.ts";
import { diffDrafts, WATCH_POLL_MS, type WatchDeps, type WatchTimers, workspaceWatch } from "../src/agent/workspace/watch.ts";
import { nodeWatch, type WatchFn } from "../src/agent/workspace/watch-triggers.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { LOCAL } from "../src/principal.ts";
import { trustRoot } from "../src/project-root.ts";
import { DIR_LINK } from "./support/link-or-skip.ts";

const P = "01PROJECT00000000000000000P";

// Every scan the stream runs, and the files it hashed (fin-node's own `workspaceScan`, counted).
const scans = vi.hoisted(() => ({ calls: 0, hashed: 0 }));
vi.mock("@finisher/fin-node", async (original) => {
  const m = await original<typeof import("@finisher/fin-node")>();
  return {
    ...m,
    workspaceScan: async (...a: Parameters<typeof m.workspaceScan>) => {
      const r = await m.workspaceScan(...a);
      scans.calls++;
      scans.hashed += r.files.filter((f) => f.blake3 !== undefined).length;
      return r;
    },
  };
});

let work: string;
let dir: string;
let control: ControlStore;
let store: AgentStore;
let heads: Set<string>;
let storage: string;
let pushCommit: () => void;
let closeCommits: () => void;
let commitsClosed: boolean;
let deps: WatchDeps;
let seen: WorkspaceWatchEvent[];
let fiber: Fiber.Fiber<unknown, FinError> | undefined;
let ended: FinError | "done" | undefined;
let timers: Fake;

/** Timers a test fires by hand. */
class Fake implements WatchTimers {
  readonly pending = new Map<number, { ms: number; f: () => void; repeat: boolean }>();
  /** The pending timers' periods. */
  ms() {
    return [...this.pending.values()].map((t) => t.ms).sort((a, b) => a - b);
  }
  /** Runs the pending timers of period `ms` once. */
  fireMs(ms: number) {
    for (const [id, t] of [...this.pending]) {
      if (t.ms !== ms) continue;
      if (!t.repeat) this.pending.delete(id);
      t.f();
    }
  }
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
/**
 * How long `waitFor` waits by default: 5 s on a quiet machine (`FIN_STRICT_TIMING=1`), else 60 s,
 * as `vitest.config.ts` scales its timeouts (#846: at load 34 a watcher event came after 5 s).
 * Still under the 90 s test timeout, so a missing event fails here with what was seen.
 */
const WAIT_MS = process.env.FIN_STRICT_TIMING === "1" ? 5000 : 60_000;
const waitFor = async (f: () => boolean, ms = WAIT_MS) => {
  const until = Date.now() + ms;
  while (!f()) {
    if (Date.now() > until) throw new Error(`timed out; saw ${JSON.stringify(seen.map((e) => e.type))}`);
    await new Promise((r) => setTimeout(r, 10));
  }
};
const settle = () => new Promise((r) => setTimeout(r, 150));
/** Refreshes finished (`onRefresh`, called once a scan's result is applied and the next may run). */
let refreshes = 0;
const onRefresh = () => void refreshes++;
/** Every name the real watcher reported (`heardWatch`), before the triggers filter it. */
let heard: (string | null)[] = [];
const heardWatch: WatchFn = (d, hint) =>
  nodeWatch(d, (name) => {
    heard.push(name);
    hint(name);
  });
let barriers = 0;
/** A link made in `workspace/`, once the watcher reported it (macOS: every earlier event has come). */
const barrier = async () => {
  const name = `.barrier-${barriers++}`;
  symlinkSync("nowhere", join(dir, "workspace", name));
  await waitFor(() => heard.includes(name));
};
/**
 * A watcher also reports writes made just before it armed, on macOS and Windows: that burst is
 * let through, then the test's own checks start. Nothing on Linux.
 * - **macOS** (#699): FSEvents reports the folder, `S1` and the file the test wrote before the
 *   watcher armed, some 10 to 100 ms after it arms (measured 20 of 20 times on macOS 27).
 *   Delivery is in order, so a link made after arming is a barrier: once the watcher reported
 *   it, every earlier event has come. The link arms nothing itself (a hint through a link is
 *   dropped, and the scan lists no link). Needs `heardWatch`.
 * - **Windows** reports the folder once more, right after it arms (one hint, measured on
 *   Windows 11, #710): waited for up to a second.
 */
const passArmingHint = async () => {
  if (process.platform === "darwin") {
    await barrier();
    if (timers.ms().includes(2000)) timers.fireMs(2000);
    await settle();
    return;
  }
  if (process.platform !== "win32") return;
  await waitFor(() => timers.ms().includes(2000), 1000).catch(() => undefined);
  if (timers.ms().includes(2000)) timers.fireMs(2000);
  await settle();
};
/** A burst's max wait: twice the quiet period. */
const MAX_WAIT = 4000;
const COMMIT_MS = 250;
const ROOT_CHECK_MS = 5000;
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
  heard = [];
  timers = new Fake();
  scans.calls = 0;
  scans.hashed = 0;
  refreshes = 0;
  commitsClosed = false;
  pushCommit = () => {
    throw new Error("no commit subscription yet");
  };
  // The commit stream: a test pushes a commit, or closes it as a project's close does.
  const commits = Stream.callback<unknown, FinError>((q) =>
    Effect.gen(function* () {
      pushCommit = () => void Queue.offerUnsafe(q, 1);
      closeCommits = () => void Queue.failCauseUnsafe(q, Cause.fail({ code: "ENGINE_CLOSED" } as unknown as FinError));
      yield* Effect.addFinalizer(() => Effect.sync(() => void (commitsClosed = true)));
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
    await waitFor(() => timers.armed.filter((ms) => ms === 2000).length >= 3);
    await settle();
    // Each event moved the quiet timer (a trailing one, re-armed: one pending, armed many times);
    // the burst's max wait was armed once. Nothing was reported while they ran.
    expect(timers.ms()).toEqual([2000, MAX_WAIT, ROOT_CHECK_MS]);
    expect(timers.armed.filter((ms) => ms === 2000).length).toBeGreaterThan(2);
    expect(timers.armed.filter((ms) => ms === MAX_WAIT)).toHaveLength(1);
    expect(seen).toHaveLength(1);
    timers.fireMs(2000);
    await waitFor(() => seen.length === 2);
    await settle();
    expect(types()).toEqual(["snapshot", "changed:workspace/S1/a.png"]);
    expect(seen[1]).toMatchObject({ file: { size: 11 } });
    // The refresh ended the burst: its max wait is gone too.
    expect(timers.ms()).toEqual([ROOT_CHECK_MS]);
  });

  test("max_wait_under_constant_writes: a log written all the time still refreshes the others", async () => {
    write("workspace/S1/a.png", "a");
    write("workspace/S1/log.txt", "");
    deps = { ...deps, watchTiming: { quietMs: 2000, timers } };
    start();
    await waitFor(() => seen.length === 1);
    let writing = true;
    const writer = (async () => {
      while (writing) {
        appendFileSync(join(dir, "workspace/S1/log.txt"), "line\n");
        await new Promise((r) => setTimeout(r, 15));
      }
    })();
    try {
      write("workspace/S1/b.png", "b");
      await waitFor(() => timers.ms().includes(MAX_WAIT));
      await settle();
      // The quiet period never ends; the max wait (armed at the burst's first event) does.
      timers.fireMs(MAX_WAIT);
      await waitFor(() => types().includes("added:workspace/S1/b.png"));
      // The next burst arms its own max wait.
      await waitFor(() => timers.ms().includes(MAX_WAIT));
    } finally {
      writing = false;
      await writer;
    }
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

/** A fake `fs.watch`: what was watched, closed, and a way to fail it. */
function fakeWatch() {
  const w = { dirs: [] as string[], closed: 0, fail: undefined as ((e: Error) => void) | undefined, hint: undefined as ((name: string | null) => void) | undefined };
  const watch = (d: string, hint: (name: string | null) => void) => {
    w.dirs.push(d);
    w.hint = hint;
    return {
      close: () => void w.closed++,
      on: (_: "error", f: (e: Error) => void) => void (w.fail = f),
    };
  };
  return { w, watch };
}

describe("the buffer", () => {
  test("burst_over_buffer_is_a_snapshot: 300 new files reach a fast reader as one snapshot, not WATCH_LAGGING", async () => {
    deps = { ...deps, watchTiming: { timers, native: false } };
    start();
    await waitFor(() => seen.length === 1);
    for (let i = 0; i < 300; i++) write(`workspace/S1/f${String(i).padStart(3, "0")}.txt`);
    timers.fire();
    await waitFor(() => seen.length === 2 || ended !== undefined);
    await settle();
    expect(ended).toBeUndefined();
    expect(seen.map((e) => e.type)).toEqual(["snapshot", "snapshot"]);
    expect(seen[1]).toMatchObject({ truncated: false });
    expect((seen[1] as Extract<WorkspaceWatchEvent, { type: "snapshot" }>).files).toHaveLength(300);
    // The stream goes on: a small change is an event again.
    write("workspace/S1/new.txt");
    timers.fire();
    await waitFor(() => types().includes("added:workspace/S1/new.txt"));
  });

  test("slow_reader_lagging: a reader that does not read is ended WATCH_LAGGING", async () => {
    let refreshed = 0;
    deps = { ...deps, watchTiming: { timers, native: false, onRefresh: () => void refreshed++ } };
    let release!: () => void;
    const gate = new Promise<void>((r) => (release = r));
    ended = undefined;
    // The reader takes the snapshot, then stops reading.
    fiber = Effect.runFork(
      Stream.runForEach(workspaceWatch(deps, LOCAL, P), (e) =>
        Effect.promise(async () => {
          seen.push(e);
          if (seen.length === 1) await gate;
        }),
      ).pipe(
        Effect.matchCause({
          onFailure: (c) => void (ended = Cause.squash(c) as FinError),
          onSuccess: () => void (ended = "done"),
        }),
      ),
    );
    await waitFor(() => seen.length === 1);
    // 50 new files a refresh: events while they fit, then snapshots, then none fits. An ended
    // stream refreshes no more.
    let rounds = 0;
    for (; rounds < 40; rounds++) {
      for (let i = 0; i < 50; i++) write(`workspace/S1/r${rounds}-${i}.txt`);
      const before = refreshed;
      timers.fire();
      const ok = await waitFor(() => refreshed > before, 1000).then(
        () => true,
        () => false,
      );
      if (!ok) break;
    }
    expect(rounds).toBeGreaterThan(5);
    release();
    await waitFor(() => ended !== undefined);
    expect(ended).toMatchObject({ code: "WATCH_LAGGING", details: { buffer: 256 } });
  }, 90_000);
});

describe("the triggers", () => {
  test("root_removed_rearms: workspace/ removed falls back to the poll, and its return arms the watcher again", async () => {
    write("workspace/S1/a.png", "a");
    deps = { ...deps, watchTiming: { quietMs: 2000, timers, watch: heardWatch } };
    start();
    await waitFor(() => seen.length === 1);
    await passArmingHint();
    expect(timers.ms()).toEqual([ROOT_CHECK_MS]);
    rmSync(join(dir, "workspace"), { recursive: true });
    await waitFor(() => timers.ms().includes(2000));
    timers.fireMs(2000);
    await waitFor(() => types().includes("removed:workspace/S1/a.png"));
    // The watcher died with its folder: a poll stands in.
    await waitFor(() => timers.ms().includes(WATCH_POLL_MS));
    write("workspace/S1/b.png", "b");
    timers.fireMs(WATCH_POLL_MS);
    await waitFor(() => types().includes("added:workspace/S1/b.png"));
    await passArmingHint();
    // Watched again: no poll left, and a write arms the quiet period.
    expect(timers.ms()).toEqual([ROOT_CHECK_MS]);
    await settle();
    write("workspace/S1/c.png", "c");
    await waitFor(() => timers.ms().includes(2000));
  });

  test("no_workspace_at_start: the poll arms the watcher once workspace/ appears", async () => {
    deps = { ...deps, watchTiming: { quietMs: 2000, timers, watch: heardWatch } };
    start();
    await waitFor(() => seen.length === 1);
    expect(seen[0]).toMatchObject({ files: [] });
    expect(timers.ms()).toEqual([WATCH_POLL_MS]);
    write("workspace/S1/a.png", "a");
    timers.fireMs(WATCH_POLL_MS);
    await waitFor(() => types().includes("added:workspace/S1/a.png"));
    await passArmingHint();
    expect(timers.ms()).toEqual([ROOT_CHECK_MS]);
    await settle();
    write("workspace/S1/b.png", "b");
    await waitFor(() => timers.ms().includes(2000));
  });

  test("link_hints_ignored: a write behind a link inside workspace/ arms nothing", async () => {
    const outside = mkdtempSync(join(work, "out-"));
    write("workspace/S1/a.png", "a");
    symlinkSync(outside, join(dir, "workspace/S1/link"), DIR_LINK);
    deps = { ...deps, watchTiming: { quietMs: 2000, timers, watch: heardWatch } };
    start();
    await waitFor(() => seen.length === 1);
    await settle();
    await passArmingHint();
    const armed = timers.armed.length;
    for (let i = 0; i < 5; i++) writeFileSync(join(outside, `x${i}`), "x");
    if (process.platform === "darwin") await barrier();
    await settle();
    await settle();
    // Linux reports nothing written before the watcher armed (macOS and Windows do: passed above).
    if (process.platform === "linux") expect(timers.armed).toEqual([ROOT_CHECK_MS]);
    expect(timers.armed.slice(armed)).toEqual([]);
    expect(timers.ms()).toEqual([ROOT_CHECK_MS]);
    // A write in the tree still does.
    write("workspace/S1/b.png", "b");
    await waitFor(() => timers.ms().includes(2000));
  });

  test("commit_during_first_scan: a commit that lands while the snapshot is read still registers", async () => {
    write("workspace/S1/reg.png", "REG");
    write("assets/reg-0123456789abcdef.png", "REG");
    store.placements.record({ projectId: P, path: "assets/reg-0123456789abcdef.png", blake3: blake3Hex(Buffer.from("REG")), at: 1 });
    let reads = 0;
    deps = {
      ...deps,
      watchTiming: { quietMs: 40, commitMs: 10 },
      // The first scan reads the heads before the commit; the commit lands during that scan.
      headPaths: () =>
        Effect.sync(() => {
          if (reads++ > 0) return new Set(["assets/reg-0123456789abcdef.png"]);
          try {
            pushCommit();
          } catch {
            // Not subscribed yet: the commit is lost to this stream.
          }
          return new Set<string>();
        }),
    } as WatchDeps;
    start();
    await waitFor(() => types().includes("registered:workspace/S1/reg.png"));
  });

  test("commit_refreshes_debounced: three commits at once are one refresh", async () => {
    deps = { ...deps, watchTiming: { timers, native: false } };
    start();
    await waitFor(() => seen.length === 1);
    await settle();
    const before = scans.calls;
    pushCommit();
    pushCommit();
    pushCommit();
    await settle();
    expect(scans.calls).toBe(before);
    expect(timers.armed.filter((ms) => ms === COMMIT_MS)).toHaveLength(1);
    timers.fireMs(COMMIT_MS);
    await settle();
    expect(scans.calls - before).toBeGreaterThan(0);
    expect(scans.calls - before).toBeLessThanOrEqual(2);
    // Nothing pending: the next commit arms its own.
    pushCommit();
    await waitFor(() => timers.ms().includes(COMMIT_MS));
  });

  test("unchanged_registered_file_not_rehashed: a refresh hashes only files it has not hashed", async () => {
    write("workspace/S1/reg.png", "REG");
    write("assets/reg-0123456789abcdef.png", "REG");
    store.placements.record({ projectId: P, path: "assets/reg-0123456789abcdef.png", blake3: blake3Hex(Buffer.from("REG")), at: 1 });
    heads.add("assets/reg-0123456789abcdef.png");
    deps = { ...deps, watchTiming: { timers, native: false, racyMs: 0, onRefresh } };
    // With no racy window a file is kept only when its mtime and ctime are before the scan's
    // clock reading: let a timestamp tick pass first (Windows stamps files at ~15.6 ms; a scan
    // in the same tick as the write hashed the file again on the next refresh, #739).
    await new Promise((r) => setTimeout(r, 50));
    start();
    await waitFor(() => seen.length === 1);
    expect(seen[0]).toMatchObject({ files: [] });
    expect(scans.hashed).toBe(1);
    for (let i = 0; i < 2; i++) {
      const before = scans.calls;
      const done = refreshes;
      timers.fireMs(WATCH_POLL_MS);
      await waitFor(() => scans.calls > before && refreshes > done);
    }
    expect(scans.hashed).toBe(1);
    // A changed file is hashed again (same size, new bytes: it is a draft now).
    writeFileSync(join(dir, "workspace/S1/reg.png"), "XYZ");
    timers.fireMs(WATCH_POLL_MS);
    await waitFor(() => types().includes("added:workspace/S1/reg.png"));
    expect(scans.hashed).toBe(2);
  });
});

describe("the watcher's life", () => {
  test("a sync root is never watched", async () => {
    storage = "sync:dropbox";
    const { w, watch } = fakeWatch();
    deps = { ...deps, watchTiming: { timers, watch } };
    mkdirSync(join(dir, "workspace"));
    start();
    await waitFor(() => seen.length === 1);
    expect(w.dirs).toEqual([]);
    timers.fire();
    await settle();
    expect(w.dirs).toEqual([]);
  });

  test("a failing watcher falls back to the poll", async () => {
    const { w, watch } = fakeWatch();
    deps = { ...deps, watchTiming: { timers, watch } };
    mkdirSync(join(dir, "workspace"));
    start();
    await waitFor(() => seen.length === 1);
    expect(w.dirs).toEqual([join(dir, "workspace")]);
    expect(timers.ms()).toEqual([ROOT_CHECK_MS]);
    w.fail?.(Object.assign(new Error("ENOSPC"), { code: "ENOSPC" }));
    expect(w.closed).toBe(1);
    expect(timers.ms()).toEqual([WATCH_POLL_MS]);
  });

  test("the finalizer closes the watcher and the commit subscription", async () => {
    const { w, watch } = fakeWatch();
    deps = { ...deps, watchTiming: { timers, watch } };
    mkdirSync(join(dir, "workspace"));
    start();
    await waitFor(() => seen.length === 1);
    expect(w.closed).toBe(0);
    expect(commitsClosed).toBe(false);
    await Effect.runPromise(Fiber.interrupt(fiber!));
    fiber = undefined;
    expect(w.closed).toBe(1);
    await waitFor(() => commitsClosed);
  });

  test("a failed refresh ends the stream with its error", async () => {
    let roots = 0;
    deps = { ...deps, watchTiming: { timers, native: false }, rootOf: async () => (roots++ < 2 ? trustRoot(dir) : undefined) };
    start();
    await waitFor(() => seen.length === 1);
    timers.fire();
    await waitFor(() => ended !== undefined);
    expect(ended).toMatchObject({ code: "PROJECT_NOT_FOUND" });
  });
});

describe("what the stream keeps", () => {
  test("known_is_bounded: a truncated refresh carries at most `max` files it did not see", () => {
    const f = (path: string) => ({ path, size: 1, mtime: 1, registered: false });
    let known = new Map([...Array(10).keys()].map((i) => [`workspace/a${i}`, f(`workspace/a${i}`)]));
    for (let round = 0; round < 5; round++) {
      const files = [...Array(4).keys()].map((i) => f(`workspace/r${round}-${i}`));
      known = diffDrafts(known, { files, truncated: true }, 12).next;
      expect(known.size).toBeLessThanOrEqual(12);
      // What this refresh saw is always kept.
      for (const file of files) expect(known.has(file.path)).toBe(true);
    }
  });
});

describe("the re-review", () => {
  test("root_swapped_rechecked: a folder swapped under a live watcher is found by the root check", async () => {
    const { w, watch } = fakeWatch();
    write("workspace/S1/a.png", "a");
    deps = { ...deps, watchTiming: { timers, watch } };
    start();
    await waitFor(() => seen.length === 1);
    // While watched, only the slow root check is pending.
    expect(timers.ms()).toEqual([ROOT_CHECK_MS]);
    // `mv workspace x && mkdir workspace`: Node's watcher goes silent.
    renameSync(join(dir, "workspace"), join(dir, "x"));
    write("workspace/S1/b.png", "b");
    timers.fireMs(ROOT_CHECK_MS);
    await waitFor(() => types().includes("added:workspace/S1/b.png") && types().includes("removed:workspace/S1/a.png"));
    // The old watcher is closed and the new folder watched.
    expect(w.closed).toBe(1);
    expect(w.dirs).toEqual([join(dir, "workspace"), join(dir, "workspace")]);
    expect(timers.ms()).toEqual([ROOT_CHECK_MS]);
    // An unchanged root refreshes nothing.
    const before = scans.calls;
    timers.fireMs(ROOT_CHECK_MS);
    await settle();
    expect(scans.calls).toBe(before);
  });

  test("refresh_defect_ends_stream: a defect in a refresh ends the stream, never hangs it", async () => {
    let reads = 0;
    deps = {
      ...deps,
      watchTiming: { timers, native: false },
      headPaths: () => {
        if (reads++ > 0) throw new Error("boom");
        return Effect.succeed(heads);
      },
    } as WatchDeps;
    start();
    await waitFor(() => seen.length === 1);
    timers.fire();
    await waitFor(() => ended !== undefined);
  });

  test("link_replacing_known_draft: a hint through a link that replaced a draft still refreshes", async () => {
    const outside = mkdtempSync(join(work, "out-"));
    const { w, watch } = fakeWatch();
    write("workspace/S1/f.png", "f");
    deps = { ...deps, watchTiming: { quietMs: 2000, timers, watch } };
    start();
    await waitFor(() => seen.length === 1);
    // A new link the bin never listed: its activity is dropped.
    symlinkSync(outside, join(dir, "workspace/S1/other"), DIR_LINK);
    w.hint?.("S1/other/x");
    w.hint?.("S1/other");
    expect(timers.ms()).toEqual([ROOT_CHECK_MS]);
    // `rm f.png; ln -s dir f.png`: arrives only as `rename f.png/x`.
    unlinkSync(join(dir, "workspace/S1/f.png"));
    symlinkSync(outside, join(dir, "workspace/S1/f.png"), DIR_LINK);
    w.hint?.("S1/f.png/x");
    expect(timers.ms()).toContain(2000);
    timers.fireMs(2000);
    await waitFor(() => types().includes("removed:workspace/S1/f.png"));
  });

  test("racy_hash_not_cached: a file changed within a second of the scan is hashed again", async () => {
    write("workspace/S1/reg.png", "REG");
    write("assets/reg-0123456789abcdef.png", "REG");
    store.placements.record({ projectId: P, path: "assets/reg-0123456789abcdef.png", blake3: blake3Hex(Buffer.from("REG")), at: 1 });
    heads.add("assets/reg-0123456789abcdef.png");
    deps = { ...deps, watchTiming: { timers, native: false, onRefresh } };
    start();
    await waitFor(() => seen.length === 1);
    expect(scans.hashed).toBe(1);
    const refresh = async () => {
      const before = scans.calls;
      const done = refreshes;
      timers.fireMs(WATCH_POLL_MS);
      await waitFor(() => scans.calls > before && refreshes > done);
    };
    await refresh();
    expect(scans.hashed).toBe(2);
    await new Promise((r) => setTimeout(r, 1100));
    await refresh();
    expect(scans.hashed).toBe(3);
    await refresh();
    expect(scans.hashed).toBe(3);
  });

  test("failing_watcher_backs_off: after three failures the stream stays on the poll", async () => {
    const { w, watch } = fakeWatch();
    deps = { ...deps, watchTiming: { timers, watch, onRefresh } };
    mkdirSync(join(dir, "workspace"));
    start();
    await waitFor(() => seen.length === 1);
    // A poll re-arms the watcher before it refreshes: its refresh's end is the step's end.
    const poll = async () => {
      const done = refreshes;
      timers.fireMs(WATCH_POLL_MS);
      await waitFor(() => refreshes > done);
    };
    for (let i = 1; i <= 3; i++) {
      expect(w.dirs).toHaveLength(i);
      w.fail?.(Object.assign(new Error("ENOSPC"), { code: "ENOSPC" }));
      expect(timers.ms()).toEqual([WATCH_POLL_MS]);
      await poll();
    }
    expect(w.dirs).toHaveLength(3);
    await poll();
    expect(w.dirs).toHaveLength(3);
    expect(timers.ms()).toEqual([WATCH_POLL_MS]);
  });

  test("finalizer_interrupts_scan: a closed stream's refresh stops", async () => {
    let reads = 0;
    let interrupted = false;
    deps = {
      ...deps,
      watchTiming: { timers, native: false },
      headPaths: () => (reads++ > 0 ? Effect.never.pipe(Effect.onInterrupt(() => Effect.sync(() => void (interrupted = true)))) : Effect.succeed(heads)),
    } as WatchDeps;
    start();
    await waitFor(() => seen.length === 1);
    timers.fire();
    await waitFor(() => reads === 2);
    await Effect.runPromise(Fiber.interrupt(fiber!));
    fiber = undefined;
    await waitFor(() => interrupted);
  });
});

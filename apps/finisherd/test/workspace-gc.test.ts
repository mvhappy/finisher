// `fin workspace ls|gc` over the real native tree calls and a real `control.db` (plan 7G Task 11,
// Decisions 12 and 13; Gitea #502): which files gc lists, that it deletes exactly the kept list
// under the workspace lock (re-checking each file), and that nothing outside the trees, nothing
// any commit named and nothing of a live session is ever a candidate. The chain, the rule's card
// and the console are `workspace-server.test.ts`'s.
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, renameSync, rmSync, utimesSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import type { FinError, Principal, Probe, Session, WorkspaceGcSuccess } from "@finisher/contracts";
import { blake3Hex } from "@finisher/fin-node";
import { Deferred, Effect, Fiber } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { manualClock, systemIds } from "../src/agent/clock.ts";
import { AgentStore } from "../src/agent/store.ts";
import { GC_AGES, type GcDeps, GcLists, type GcRequest, LIST_TTL_MS, workspaceGc } from "../src/agent/workspace/gc.ts";
import { CommittedCache, committedPaths, type HistorySource } from "../src/agent/workspace/history.ts";
import { workspaceList } from "../src/agent/workspace/list.ts";
import { writeSpill } from "../src/agent/workspace/spill.ts";
import { WorkspaceLock } from "../src/agent/workspace/lock.ts";
import { type PlaceDeps, placingCommit, placeWorkspaceFile, STAGING_DIR, workspaceTarget } from "../src/agent/workspace/place.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { finError } from "../src/errors.ts";
import { trustRoot } from "../src/project-root.ts";
import { LOCAL } from "../src/principal.ts";
import { DIR_LINK, linkOrSkip } from "./support/link-or-skip.ts";

const P = "01PROJECT00000000000000000P";
const DAY = 24 * 3_600_000;
/** The name a placed copy of the bytes `e5` carries. */
const E5 = blake3Hex(Buffer.from("e5")).slice(0, 16);

let work: string;
let dir: string;
let control: ControlStore;
let store: AgentStore;
let now: number;
let sessions: Map<string, Session>;
let committed: Set<string>;
let heads: Set<string>;
let audits: Array<Record<string, unknown>>;
let deps: GcDeps;

const agent = (id: string): Principal => ({ kind: "agent", id, scopes: ["project.read", "project.write"], projects: [P], branches: "*", human: false });
const session = (id: string, status: Session["status"]) => sessions.set(id, { id, projectId: P, status } as Session);
const write = (rel: string, bytes: string | Buffer = rel, ageMs = 0) => {
  const p = join(dir, rel);
  mkdirSync(join(p, ".."), { recursive: true });
  writeFileSync(p, bytes);
  // At least a second old against the test's `now`, whatever the wall clock did meanwhile (a
  // loaded host can take longer than `now`'s lead to get here: #731 review).
  const at = (now - Math.max(ageMs, 1000)) / 1000;
  utimesSync(p, at, at);
  return p;
};
/** A placement row for `rel` (its file written), placed `ageMs` ago. */
const placed = (rel: string, o: { ageMs?: number; session?: string; bytes?: string } = {}) => {
  const bytes = o.bytes ?? rel;
  write(rel, bytes, o.ageMs ?? 0);
  store.placements.record({ projectId: P, path: rel, blake3: blake3Hex(Buffer.from(bytes)), ...(o.session === undefined ? {} : { sessionId: o.session }), at: now - (o.ageMs ?? 0) });
};
/** The workspace lock, telling each caller's number when it asks and the order they get it in. */
class WatchedLock extends WorkspaceLock {
  readonly order: number[] = [];
  #calls = 0;
  readonly #asks: Array<(n: number) => void> = [];
  /** The number of the next caller to ask for the lock, once it has asked. */
  nextAsk(): Promise<number> {
    return new Promise((r) => this.#asks.push(r));
  }
  override with<A, E, R>(projectId: string, effect: Effect.Effect<A, E, R>): Effect.Effect<A, E, R> {
    return Effect.suspend(() => {
      const n = ++this.#calls;
      this.#asks.shift()?.(n);
      return super.with(projectId, Effect.andThen(Effect.sync(() => void this.order.push(n)), effect));
    });
  }
}
const run = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(e);
const fail = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(Effect.flip(e));
const gc = (req: Partial<GcRequest> = {}, p: Principal = LOCAL) => run(workspaceGc(deps, p, { projectId: P, ...req } as GcRequest));
const dry = (req: Partial<GcRequest> = {}, p: Principal = LOCAL) => gc({ ...req, dryRun: true }, p);
/** A dry run, then the deletion of exactly its list. */
const listThenDelete = async (req: Partial<GcRequest> = {}) => {
  const l = await dry(req);
  return { listed: l, done: await gc({ ...req, list: l.list }) };
};

beforeAll(() => {
  work = realpathSync(mkdtempSync(join(tmpdir(), "fin-ws-gc-")));
});
afterAll(() => {
  rmSync(work, { recursive: true, force: true });
});
beforeEach(() => {
  dir = mkdtempSync(join(work, "P-"));
  const sd = mkdtempSync(join(work, "sd-"));
  // A little ahead: files written now are older than "now".
  now = Date.now() + 5_000;
  const clock = manualClock(now);
  control = openControlStore(sd, { serverId: "sid", checkpoint: false });
  store = new AgentStore(control, sd, clock, systemIds(clock));
  sessions = new Map();
  committed = new Set();
  heads = new Set();
  audits = [];
  deps = {
    rootOf: () => trustRoot(dir),
    session: (id) => sessions.get(id),
    defaultBranchOf: () => "main",
    placements: store.placements,
    lock: store.placements.lock,
    headPaths: () => Effect.succeed(heads),
    committedPaths: () => Effect.succeed(committed),
    now: () => now,
    lists: new GcLists(),
    audited: (_p, e) => void audits.push({ ...e }),
  };
});
afterEach(async () => {
  await control.close();
});

describe("what gc lists", () => {
  test("gc_candidates_rules: ended sessions' unregistered files, old look/qa files, never-committed placements and staging leftovers", async () => {
    session("S1", "ended");
    session("S2", "running");
    write("workspace/S1/draft.png", "d");
    write("workspace/S1/sub/b.txt", "b");
    // Registered: the bytes of a placement a commit named.
    write("workspace/S1/logo.svg", "LOGO");
    placed("assets/logo-0123456789abcdef.svg", { bytes: "LOGO", ageMs: 30 * DAY });
    committed.add("assets/logo-0123456789abcdef.svg");
    write("workspace/S2/live.png", "l");
    write("workspace/shared/look/old.png", "o", 8 * DAY);
    write("workspace/shared/look/new.png", "n", 6 * DAY);
    write("workspace/shared/qa/old.json", "q", 8 * DAY);
    write("workspace/shared/exports/old.mp4", "e", 30 * DAY);
    write("workspace/shared/other/old.txt", "x", 30 * DAY);
    write("workspace/top.txt", "t", 30 * DAY);
    placed("assets/a-1111111111111111.png", { ageMs: 25 * 3_600_000 });
    placed("assets/b-2222222222222222.png", { ageMs: 23 * 3_600_000 });
    // Named by a commit, never marked (#502: the commit lands before the mark).
    placed("assets/c-3333333333333333.png", { ageMs: 30 * DAY });
    committed.add("assets/c-3333333333333333.png");
    placed("assets/d-4444444444444444.png", { ageMs: 30 * DAY });
    store.placements.committed(P, ["assets/d-4444444444444444.png"], now);
    // No row (#502): a placed copy's name, old enough; a user's own file is never one.
    write(`assets/e-${E5}.png`, "e5", 25 * 3_600_000);
    write("assets/my logo.png", "mine", 30 * DAY);
    // A user's own file named like a copy, but not of its content (review 8): never listed.
    write("assets/foo-0123456789abcdef.png", "foo", 30 * DAY);
    write("assets/sub/f-6666666666666666.png", "f6", 30 * DAY);
    write(`${STAGING_DIR}/0123abcd`, "s", 2 * 3_600_000);
    write(`${STAGING_DIR}/fresh`, "s", 60_000);
    write("media/linked.mov", "m", 30 * DAY);
    const l = await dry();
    expect(l.deletedFiles).toEqual([
      ".finisher/tmp/place/0123abcd",
      "assets/a-1111111111111111.png",
      `assets/e-${E5}.png`,
      "workspace/S1/draft.png",
      "workspace/S1/sub/b.txt",
      "workspace/shared/look/old.png",
      "workspace/shared/qa/old.json",
    ]);
    expect(l).toMatchObject({ dryRun: true, skipped: [], list: { count: 7, paths: l.deletedFiles } });
    expect(l.list.hash).toMatch(/^sha256:[0-9a-f]{64}$/);
    expect(l.bytes).toBe(l.list.bytes);
    // `olderMs` raises every rule's age; one under a rule's never lowers it.
    expect((await dry({ olderMs: 9 * DAY })).deletedFiles).toEqual([]);
    expect((await dry({ olderMs: 1 })).deletedFiles).toEqual(l.deletedFiles);
    expect((await dry({ olderMs: 7.5 * DAY })).deletedFiles).toEqual(["workspace/shared/look/old.png", "workspace/shared/qa/old.json"]);
    // `session`: that ended session's files and its own placements only.
    placed("assets/g-7777777777777777.png", { ageMs: 2 * DAY, session: "S1" });
    expect((await dry({ session: "S1" })).deletedFiles).toEqual(["assets/g-7777777777777777.png", "workspace/S1/draft.png", "workspace/S1/sub/b.txt"]);
    expect((await dry({ session: "S2" })).deletedFiles).toEqual([]);
    expect((await fail(workspaceGc(deps, LOCAL, { projectId: P, session: "../assets", dryRun: true }))).details).toMatchObject({ field: "session" });
  });

  test("gc_candidates_rules: a placement that a commit named once is never listed, even once no head uses it", async () => {
    placed("assets/old-1111111111111111.png", { ageMs: 40 * DAY });
    expect((await dry()).deletedFiles).toEqual(["assets/old-1111111111111111.png"]);
    committed.add("assets/old-1111111111111111.png");
    expect((await dry({ olderMs: 1 })).deletedFiles).toEqual([]);
  });

  test("gc_never_touches_referenced_or_live", async () => {
    session("S2", "running");
    session("S3", "idle");
    session("S4", "interrupted");
    for (const s of ["S2", "S3", "S4"]) write(`workspace/${s}/f.png`, s, 30 * DAY);
    write("workspace/shared/exports/cut.mp4", "e", 30 * DAY);
    placed("assets/used-1111111111111111.png", { ageMs: 30 * DAY });
    committed.add("assets/used-1111111111111111.png");
    write("media/interview.mov", "m", 30 * DAY);
    write("other/x.png", "x", 30 * DAY);
    // Another project's session folder, and a folder that is no session.
    sessions.set("S9", { id: "S9", projectId: "01OTHER0000000000000000000", status: "ended" } as Session);
    write("workspace/S9/f.png", "9", 30 * DAY);
    write("workspace/nobody/f.png", "n", 30 * DAY);
    expect((await dry({ olderMs: 1 })).deletedFiles).toEqual([]);
  });

  test("gc_dry_run_lists: nothing is deleted; the hash alone shows the kept list again", async () => {
    session("S1", "ended");
    write("workspace/S1/a.png", "a");
    const l = await dry();
    expect(existsSync(join(dir, "workspace/S1/a.png"))).toBe(true);
    write("workspace/S1/b.png", "b");
    // The kept list, not a new listing.
    expect(await dry({ list: { hash: l.list.hash } })).toEqual(l);
    expect((await dry()).deletedFiles).toEqual(["workspace/S1/a.png", "workspace/S1/b.png"]);
    now += LIST_TTL_MS + 1;
    expect((await fail(workspaceGc(deps, LOCAL, { projectId: P, dryRun: true, list: { hash: l.list.hash } }))).details).toMatchObject({ reason: "listExpired" });
  });
});

describe("what gc deletes", () => {
  test("deletes the kept list only: a file added after the listing stays, a changed one is skipped", async () => {
    session("S1", "ended");
    write("workspace/S1/a.png", "a");
    write("workspace/S1/b.png", "b");
    placed("assets/p-1111111111111111.png", { ageMs: 2 * DAY });
    const l = await dry();
    write("workspace/S1/new.png", "new");
    write("workspace/S1/b.png", "b changed");
    const r = await gc({ list: l.list });
    expect(r).toEqual<WorkspaceGcSuccess>({
      list: l.list,
      deletedFiles: ["assets/p-1111111111111111.png", "workspace/S1/a.png"],
      skipped: [{ path: "workspace/S1/b.png", reason: "changed" }],
      bytes: "assets/p-1111111111111111.png".length + 1,
      foldersTotal: 0,
    });
    expect(existsSync(join(dir, "workspace/S1/new.png"))).toBe(true);
    expect(readFileSync(join(dir, "workspace/S1/b.png"), "utf8")).toBe("b changed");
    // The deleted placement's row went; the list is used up.
    expect(store.placements.get(P, "assets/p-1111111111111111.png")).toBeUndefined();
    expect((await fail(workspaceGc(deps, LOCAL, { projectId: P, list: l.list }))).details).toMatchObject({ reason: "listExpired" });
    // gc_audited: one row of counts, no path.
    expect(audits).toEqual([{ projectId: P, count: 2, bytes: r.bytes, skipped: 1, folders: r.foldersTotal }]);
  });

  // 7G Task 17 (#689): on Windows a file another process holds open without delete sharing
  // cannot go: it is skipped `busy`, kept, and the next gc after the close deletes it. Node opens
  // every file with delete sharing, so PowerShell holds it.
  test.runIf(process.platform === "win32")("gc_busy_file_skipped_then_deleted_after_close", async () => {
    session("S1", "ended");
    const held = write("workspace/S1/held.png", "h");
    write("workspace/S1/free.png", "f");
    const ready = join(work, `held-${basename(dir)}`);
    const q = (p: string) => `'${p.replaceAll("'", "''")}'`;
    const ps = `$ErrorActionPreference = 'Stop'; $f = [IO.File]::Open(${q(held)}, 'Open', 'Read', 'None'); Set-Content -LiteralPath ${q(ready)} x; Start-Sleep 30`;
    const { spawn } = await import("node:child_process");
    const child = spawn("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command", ps], { stdio: "ignore", windowsHide: true });
    let spawnError: Error | undefined;
    const exited = new Promise((r) => {
      child.once("exit", r);
      child.once("error", (e) => r((spawnError = e)));
    });
    try {
      for (let i = 0; i < 300 && !existsSync(ready) && spawnError === undefined; i++) await new Promise((r) => setTimeout(r, 50));
      expect(spawnError).toBeUndefined();
      expect(existsSync(ready)).toBe(true);
      const { done } = await listThenDelete();
      expect(done.deletedFiles).toEqual(["workspace/S1/free.png"]);
      expect(done.skipped).toEqual([{ path: "workspace/S1/held.png", reason: "busy" }]);
      expect(existsSync(held)).toBe(true);
    } finally {
      child.kill();
      await exited;
    }
    const again = await listThenDelete();
    expect(again.done.deletedFiles).toEqual(["workspace/S1/held.png"]);
    expect(existsSync(held)).toBe(false);
  }, 60_000);

  test("the list sent must be the one the server made; a deletion needs one", async () => {
    session("S1", "ended");
    write("workspace/S1/a.png", "a");
    write("workspace/S1/b.png", "b");
    const l = await dry();
    for (const list of [{ hash: l.list.hash }, { ...l.list, count: 1 }, { ...l.list, paths: ["workspace/S1/a.png"] }, { ...l.list, bytes: 99 }]) {
      expect((await fail(workspaceGc(deps, LOCAL, { projectId: P, list }))).details, JSON.stringify(list)).toMatchObject({ reason: "listMismatch" });
    }
    expect((await fail(workspaceGc(deps, LOCAL, { projectId: P }))).details).toMatchObject({ reason: "listRequired" });
    expect((await fail(workspaceGc(deps, LOCAL, { projectId: P, list: { ...l.list, hash: "sha256:00" } }))).details).toMatchObject({ reason: "listExpired" });
    expect(existsSync(join(dir, "workspace/S1/a.png"))).toBe(true);
    // Another project cannot use the list.
    expect((await fail(workspaceGc(deps, LOCAL, { projectId: "01OTHER0000000000000000000", list: l.list }))).code).toBeDefined();
  });

  test("gc_session_resumed_skipped: a session no longer ended under the lock keeps its files", async () => {
    session("S1", "ended");
    write("workspace/S1/a.png", "a");
    const l = await dry();
    session("S1", "idle");
    const r = await gc({ list: l.list });
    expect(r).toMatchObject({ deletedFiles: [], skipped: [{ path: "workspace/S1/a.png", reason: "resumed" }], bytes: 0 });
    expect(existsSync(join(dir, "workspace/S1/a.png"))).toBe(true);
  });

  test("gc_concurrent_commit_wins: a commit naming a listed placement lands while gc waits for the lock", async () => {
    // Every step is ordered by the lock itself, not by time (#992: a loaded host took longer than
    // the old 20 ms waits to reach the lock, so gc took it first).
    const lock = new WatchedLock();
    deps = { ...deps, lock };
    placed("assets/p-1111111111111111.png", { ageMs: 2 * DAY });
    const l = await dry();
    expect(l.deletedFiles).toEqual(["assets/p-1111111111111111.png"]);
    // A commit naming it holds the lock (the commit handler's `placingCommit`) until released.
    const holding = Effect.runSync(Deferred.make<void>());
    const release = Effect.runSync(Deferred.make<void>());
    const placeDeps: PlaceDeps = { placements: store.placements, ensure: () => Effect.void, dirOf: () => dir, isSession: () => false, now: () => now, lock };
    const tx = { ops: [{ op: "asset.add", id: "$a", location: { root: { kind: "project" }, path: "assets/p-1111111111111111.png" } }] };
    const held = Effect.andThen(Deferred.succeed(holding, undefined), Effect.andThen(Deferred.await(release), Effect.succeed("landed")));
    const commitAsks = lock.nextAsk();
    const commit = Effect.runFork(placingCommit(placeDeps, P, tx, held));
    const c = await commitAsks;
    await Effect.runPromise(Deferred.await(holding));
    const gcAsks = lock.nextAsk();
    const deleting = gc({ list: l.list });
    const g = await gcAsks;
    // Asked while the commit holds it: gets it only after gc, so gc was already waiting.
    const probeAsks = lock.nextAsk();
    const probe = Effect.runPromise(lock.with(P, Effect.void));
    const q = await probeAsks;
    expect(existsSync(join(dir, "assets/p-1111111111111111.png"))).toBe(true);
    Effect.runSync(Deferred.succeed(release, undefined));
    expect(await Effect.runPromise(Fiber.join(commit))).toBe("landed");
    const r = await deleting;
    await probe;
    expect(lock.order.slice(-3)).toEqual([c, g, q]);
    expect(r).toMatchObject({ deletedFiles: [], skipped: [{ path: "assets/p-1111111111111111.png", reason: "committed" }] });
    expect(existsSync(join(dir, "assets/p-1111111111111111.png"))).toBe(true);
  });

  test("a commit's record that names a listed placement (its mark lost) wins too", async () => {
    placed("assets/p-1111111111111111.png", { ageMs: 2 * DAY });
    const l = await dry();
    committed.add("assets/p-1111111111111111.png");
    expect((await gc({ list: l.list })).skipped).toEqual([{ path: "assets/p-1111111111111111.png", reason: "committed" }]);
  });

  test("gc_directory_swap_deletes_nothing_outside: a listed session folder replaced by a link to a folder outside", async () => {
    session("S1", "ended");
    write("workspace/S1/a.png", "a");
    write("workspace/S1/sub/b.png", "b");
    const l = await dry();
    const outside = mkdtempSync(join(work, "outside-"));
    // Moved out whole (the files keep their identity), a link in its place.
    renameSync(join(dir, "workspace/S1"), join(outside, "S1"));
    linkOrSkip(join(outside, "S1"), join(dir, "workspace/S1"), true);
    const r = await gc({ list: l.list });
    expect(r).toMatchObject({ deletedFiles: [], bytes: 0 });
    expect(r.skipped).toEqual([
      { path: "workspace/S1/a.png", reason: "changed" },
      { path: "workspace/S1/sub/b.png", reason: "changed" },
    ]);
    expect(existsSync(join(outside, "S1/a.png")) && existsSync(join(outside, "S1/sub/b.png"))).toBe(true);
    expect(DIR_LINK).toBeDefined();
  });

  const PNG = Buffer.from("89504e470d0a1a0a0000000d4948445200000008000000080806000000c40fbe8b", "hex");
  const pngProbe = { kind: "image", fingerprint: "fp", image: { width: 8, height: 8 } } as unknown as Probe;
  const placeDepsOf = (): PlaceDeps => ({ placements: store.placements, ensure: () => Effect.void, dirOf: () => dir, isSession: () => true, now: () => now, lock: store.placements.lock });
  /** A placing of `rel` whose probe of the staged copy waits for `gate` (it resolves `probing` with the staged path first). */
  const heldPlacing = async (rel: string) => {
    write(rel, PNG);
    const gate = Effect.runSync(Deferred.make<void>());
    let probing!: (staged: string) => void;
    const staged = new Promise<string>((r) => (probing = r));
    const target = (await workspaceTarget(dir, join(dir, rel)))!;
    const placing = Effect.runPromise(placeWorkspaceFile(placeDepsOf(), P, dir, target, (path) => Effect.andThen(Effect.sync(() => probing(path)), Effect.as(Deferred.await(gate), pngProbe))));
    return { staged, placing, release: () => Effect.runSync(Deferred.succeed(gate, undefined)) };
  };

  test("placement_waits_for_the_workspace_lock: staging and probing run while gc (or anyone) holds the lock; placing and its record wait for it", async () => {
    write("workspace/S1/logo.png", PNG);
    const acquired = Effect.runSync(Deferred.make<void>());
    const release = Effect.runSync(Deferred.make<void>());
    const held = Effect.runFork(store.placements.lock.with(P, Effect.andThen(Deferred.succeed(acquired, undefined), Deferred.await(release))));
    await Effect.runPromise(Deferred.await(acquired));
    let probed = false;
    let onWaiting!: () => void;
    const waiting = new Promise<void>((r) => (onWaiting = r));
    const observedLock = new Proxy(store.placements.lock, {
      get(t, prop) {
        if (prop === "with") {
          return <A, E, R>(projectId: string, effect: Effect.Effect<A, E, R>) => Effect.suspend(() => (onWaiting(), t.with(projectId, effect)));
        }
        const v = Reflect.get(t, prop, t);
        return typeof v === "function" ? v.bind(t) : v;
      },
    });
    const target = (await workspaceTarget(dir, join(dir, "workspace/S1/logo.png")))!;
    const placing = Effect.runPromise(placeWorkspaceFile({ ...placeDepsOf(), lock: observedLock }, P, dir, target, () => Effect.sync(() => ((probed = true), pngProbe))));
    await waiting;
    await new Promise((r) => setImmediate(r));
    expect(probed).toBe(true);
    expect(existsSync(join(dir, "assets")) && readdirSync(join(dir, "assets")).length > 0).toBe(false);
    expect(store.placements.list(P)).toEqual([]);
    Effect.runSync(Deferred.succeed(release, undefined));
    await Effect.runPromise(Fiber.join(held));
    expect((await placing).placed?.path).toMatch(/^assets\/logo-[0-9a-f]{16}\.png$/);
    expect(store.placements.list(P).length).toBe(1);
  });

  test("a commit lands while a placing is staging (the lock is not held through the stage and probe)", async () => {
    placed("assets/p-1111111111111111.png", { ageMs: DAY });
    const p = await heldPlacing("workspace/S1/logo.png");
    await p.staged;
    let ran = false;
    const tx = { ops: [{ op: "asset.add", id: "$a", location: { root: { kind: "project" }, path: "assets/p-1111111111111111.png" } }] };
    await Effect.runPromise(placingCommit(placeDepsOf(), P, tx, Effect.sync(() => void (ran = true))));
    expect(ran).toBe(true);
    p.release();
    expect((await p.placing).placed?.path).toMatch(/^assets\/logo-/);
  });

  test("gc never lists a staging file a placing is still using; placings of one project stage one at a time", async () => {
    write(`${STAGING_DIR}/leftover`, "x", 2 * 3_600_000);
    const first = await heldPlacing("workspace/S1/a.png");
    const staged = await first.staged;
    const second = await heldPlacing("workspace/S1/b.png");
    // Hours on, the staging file in use is no leftover.
    now += 3 * 3_600_000;
    expect((await dry()).list.paths).toEqual([`${STAGING_DIR}/leftover`]);
    expect(existsSync(staged)).toBe(true);
    await new Promise((r) => setTimeout(r, 50));
    // The second waits in the project's staging queue: one staging file at a time.
    expect(readdirSync(join(dir, STAGING_DIR)).sort()).toEqual([basename(staged), "leftover"].sort());
    first.release();
    await first.placing;
    await second.staged;
    second.release();
    await second.placing;
    expect(readdirSync(join(dir, STAGING_DIR))).toEqual(["leftover"]);
  });
});

describe("the staging queue lets go (#668 re-review)", () => {
  const PNG = Buffer.from("89504e470d0a1a0a0000000d4948445200000008000000080806000000c40fbe8b", "hex");
  const placeDepsOf = (): PlaceDeps => ({ placements: store.placements, ensure: () => Effect.void, dirOf: () => dir, isSession: () => true, now: () => now, lock: store.placements.lock });

  test("after a placing fails, or is interrupted, its staging name leaves the in-flight set: a leftover there is listed again once old", async () => {
    write("workspace/S1/logo.png", PNG);
    const target = (await workspaceTarget(dir, join(dir, "workspace/S1/logo.png")))!;
    const names: string[] = [];
    // One fails in its probe; one is interrupted while probing.
    const failed = await Effect.runPromise(Effect.flip(placeWorkspaceFile(placeDepsOf(), P, dir, target, (staged) => Effect.andThen(Effect.sync(() => names.push(basename(staged))), Effect.fail(finError("ASSET_UNREADABLE", "unreadable", {}, "x"))))));
    expect(failed.code).toBe("ASSET_UNREADABLE");
    let probing!: () => void;
    const started = new Promise<void>((r) => (probing = r));
    const fiber = Effect.runFork(placeWorkspaceFile(placeDepsOf(), P, dir, target, (staged) => Effect.andThen(Effect.sync(() => (names.push(basename(staged)), probing())), Effect.never)));
    await started;
    expect(store.placements.lock.inFlight(P).has(names[1]!)).toBe(true);
    await Effect.runPromise(Fiber.interrupt(fiber));
    expect([...store.placements.lock.inFlight(P)]).toEqual([]);
    // A file left at either name (the native copy runs on after an interrupt) is a leftover once old.
    for (const n of names) write(`${STAGING_DIR}/${n}`, "s", 2 * 3_600_000);
    expect((await dry()).list.paths).toEqual(names.map((n) => `${STAGING_DIR}/${n}`).sort());
  });
});

describe("review fixes", () => {
  test("a_commit_after_gc_deleted_its_placement_is_refused (review 1: gc first, then the commit)", async () => {
    placed("assets/p-1111111111111111.png", { ageMs: 2 * DAY });
    expect((await listThenDelete()).done.deletedFiles).toEqual(["assets/p-1111111111111111.png"]);
    let ran = false;
    const placeDeps: PlaceDeps = { placements: store.placements, ensure: () => Effect.void, dirOf: () => dir, isSession: () => false, now: () => now, lock: store.placements.lock };
    const tx = { ops: [{ op: "asset.add", id: "$a", location: { root: { kind: "project" }, path: "assets/p-1111111111111111.png" } }] };
    const e = await Effect.runPromise(Effect.flip(placingCommit(placeDeps, P, tx, Effect.sync(() => void (ran = true)))));
    expect([e.code, (e.details as { reason?: string }).reason]).toEqual(["ASSET_NOT_FOUND", "placementGone"]);
    expect(ran).toBe(false);
  });

  test("a_placing_since_the_listing_is_changed (review 2): a row refreshed, or a row new for a row-less copy", async () => {
    placed("assets/p-1111111111111111.png", { ageMs: 2 * DAY });
    write(`assets/e-${E5}.png`, "e5", 2 * DAY);
    const l = await dry();
    expect(l.deletedFiles).toEqual([`assets/e-${E5}.png`, "assets/p-1111111111111111.png"]);
    // The same bytes placed again (its `at` moves), and a row written for the row-less copy.
    store.placements.record({ projectId: P, path: "assets/p-1111111111111111.png", blake3: blake3Hex(Buffer.from("assets/p-1111111111111111.png")), at: now });
    store.placements.record({ projectId: P, path: `assets/e-${E5}.png`, blake3: blake3Hex(Buffer.from("e5")), at: now });
    const r = await gc({ list: l.list });
    expect(r.deletedFiles).toEqual([]);
    expect(r.skipped).toEqual([
      { path: `assets/e-${E5}.png`, reason: "changed" },
      { path: "assets/p-1111111111111111.png", reason: "changed" },
    ]);
  });

  test("a_workspace_file_a_commit_named_is_never_a_candidate (review 3)", async () => {
    session("S1", "ended");
    write("workspace/S1/named.png", "n");
    write("workspace/S1/later.png", "l");
    write("workspace/shared/look/named.png", "o", 8 * DAY);
    committed.add("workspace/S1/named.png");
    committed.add("workspace/shared/look/named.png");
    const l = await dry();
    expect(l.deletedFiles).toEqual(["workspace/S1/later.png"]);
    // Named by a commit after the listing: kept.
    committed.add("workspace/S1/later.png");
    expect((await gc({ list: l.list })).skipped).toEqual([{ path: "workspace/S1/later.png", reason: "committed" }]);
  });

  test("candidates_past_many_non_candidates_are_reached (review 5)", async () => {
    session("S0", "running");
    session("S1", "ended");
    for (let i = 0; i < 4_100; i++) {
      write(`workspace/S0/f${i}.png`, "x");
      const p = `assets/a${i}-0000000000000000.png`;
      write(p, "y", 30 * DAY);
      committed.add(p);
    }
    write("workspace/S1/z.png", "z");
    placed("assets/z-1111111111111111.png", { ageMs: 2 * DAY });
    const l = await dry();
    expect(l.deletedFiles).toEqual(["assets/z-1111111111111111.png", "workspace/S1/z.png"]);
    expect(l.more).toBeUndefined();
  });

  test("kept lists are per project and a read keeps one alive (review 12)", async () => {
    session("S1", "ended");
    write("workspace/S1/a.png", "a");
    const l = await dry();
    // Another project's dry runs do not evict this one's.
    for (let i = 0; i < 100; i++) {
      deps.lists.put({ projectId: "01OTHER0000000000000000000", list: { hash: `sha256:${i}`, count: 0, bytes: 0, paths: [] }, entries: [], more: false, empty: [], at: now });
    }
    // A read 30 minutes on refreshes it: 30 more minutes later it is still kept.
    now += 30 * 60_000;
    expect((await dry({ list: { hash: l.list.hash } })).list).toEqual(l.list);
    now += 30 * 60_000;
    expect((await gc({ list: l.list })).deletedFiles).toEqual(["workspace/S1/a.png"]);
  });
});

test("committed_paths_follow_a_link_on_the_way (review 15): a commit naming a copy through a link names the copy", async () => {
  write("assets/x-1111111111111111.png", "x");
  linkOrSkip(join(dir, "assets"), join(dir, "media/linked"), true);
  const ops = [{ op: "asset.add", id: "$a", location: { root: { kind: "project" }, path: "media/linked/x-1111111111111111.png" } }];
  const src: HistorySource = { branches: () => Effect.succeed([{ id: "main", head: 1 }]), snapshot: () => Effect.die("unused"), opsSinceAt: () => Effect.succeed({ generation: { incarnation: "i", n: 0 }, ops: [{ rev: 1, tx: { ops } }] }) };
  const got = await run(committedPaths(src, P, dir, new CommittedCache()));
  expect([...got].sort()).toEqual(["assets/x-1111111111111111.png", "media/linked/x-1111111111111111.png"]);
});

describe("re-review fixes", () => {
  const placeDeps = (): PlaceDeps => ({ placements: store.placements, ensure: () => Effect.void, dirOf: () => dir, isSession: () => false, now: () => now, lock: store.placements.lock });
  const add = (path: string) => ({ ops: [{ op: "asset.add", id: "$a", location: { root: { kind: "project" }, path } }] });
  const commitOf = (path: string, plan = false) => {
    const ran = { n: 0 };
    return { ran, run: Effect.runPromiseExit(placingCommit(placeDeps(), P, add(path), Effect.sync(() => void (ran.n += 1)), { plan })) };
  };
  const reason = (e: Awaited<ReturnType<typeof commitOf>["run"]>) => (e._tag === "Failure" ? JSON.stringify(e.cause) : "ok");

  test("a gone copy named through a link on the way is refused (re-review 1)", async () => {
    placed("assets/x-1111111111111111.png", { ageMs: 2 * DAY });
    linkOrSkip(join(dir, "assets"), join(dir, "media/linked"), true);
    await listThenDelete();
    const c = commitOf("media/linked/x-1111111111111111.png");
    expect(reason(await c.run)).toContain("placementGone");
    expect(c.ran.n).toBe(0);
  });

  test("a present file is never refused, a user's link named like a copy included (re-review 2)", async () => {
    const outside = mkdtempSync(join(work, "own-"));
    writeFileSync(join(outside, "clip.mov"), "c");
    mkdirSync(join(dir, "assets"), { recursive: true });
    linkOrSkip(join(outside, "clip.mov"), join(dir, "assets/clip-0123456789abcdef.mov"));
    const c = commitOf("assets/clip-0123456789abcdef.mov");
    expect(reason(await c.run)).toBe("ok");
    expect(c.ran.n).toBe(1);
  });

  test("a dry-run commit naming a gone copy answers the same refusal, marking nothing (re-review 6)", async () => {
    placed("assets/x-1111111111111111.png", { ageMs: 2 * DAY });
    await listThenDelete();
    const c = commitOf("assets/x-1111111111111111.png", true);
    expect(reason(await c.run)).toContain("placementGone");
    expect(c.ran.n).toBe(0);
  });

  test("assets/ is read one level deep: a subfolder (an image sequence) is never read (re-review 3)", async () => {
    deps = { ...deps, scanMax: 3 };
    for (let i = 0; i < 10; i++) write(`assets/seq/frame-${i}.png`, "f", 30 * DAY);
    placed("assets/z-1111111111111111.png", { ageMs: 2 * DAY });
    const l = await dry();
    expect(l.deletedFiles).toEqual(["assets/z-1111111111111111.png"]);
    expect(l.more).toBeUndefined();
  });

  test("one read budget across the ended sessions' trees: past it, more (re-review 3)", async () => {
    deps = { ...deps, scanMax: 3 };
    session("S1", "ended");
    session("S2", "ended");
    for (const s of ["S1", "S2"]) for (let i = 0; i < 2; i++) write(`workspace/${s}/f${i}.png`, `${s}${i}`);
    const l = await dry();
    expect(l.deletedFiles.length).toBeLessThanOrEqual(3);
    expect(l.more).toBe(true);
  });

  test("put sweeps expired lists and drops empty projects (re-review 7)", async () => {
    session("S1", "ended");
    write("workspace/S1/a.png", "a");
    await dry();
    expect(deps.lists.size()).toBe(1);
    now += LIST_TTL_MS + 1;
    deps.lists.put({ projectId: "01OTHER0000000000000000000", list: { hash: "sha256:1", count: 0, bytes: 0, paths: [] }, entries: [], more: false, empty: [], at: now });
    expect([deps.lists.size(), deps.lists.size(P)]).toEqual([1, 0]);
  });

  test("two deletions of one list: the second is listExpired, one audit row (re-review 8)", async () => {
    session("S1", "ended");
    write("workspace/S1/a.png", "a");
    const l = await dry();
    const both = await Promise.allSettled([gc({ list: l.list }), gc({ list: l.list })]);
    expect(both.map((r) => r.status).sort()).toEqual(["fulfilled", "rejected"]);
    const failed = both.find((r) => r.status === "rejected") as PromiseRejectedResult;
    expect(String(failed.reason)).toContain("no longer kept");
    expect(audits).toHaveLength(1);
  });
});

describe("workspace ls", () => {
  beforeEach(() => {
    session("S1", "running");
    session("S2", "ended");
    write("workspace/S1/mine.png", "LOGO");
    write("workspace/S1/draft.txt", "d");
    write("workspace/S2/theirs.png", "t");
    write("workspace/shared/look/f.png", "f");
  });
  const ls = (req: Record<string, unknown> = {}, p: Principal = agent("S1")) => run(workspaceList(deps, p, { projectId: P, ...req }));
  const paths = (r: { files: ReadonlyArray<{ path: string }> }) => r.files.map((f) => f.path);

  test("ls_own_workspace_and_shared: a session's own folder and shared/ by default", async () => {
    const r = await ls();
    expect(paths(r)).toEqual(["workspace/S1/draft.txt", "workspace/S1/mine.png", "workspace/shared/look/f.png"]);
    expect(r.truncated).toBe(false);
    expect(r.files[1]).toMatchObject({ session: "S1", size: 4, registered: false });
    expect(r.files[2]).not.toHaveProperty("session");
    expect(Math.abs(r.files[0]!.mtime - now)).toBeLessThan(60_000);
  });

  test("ls_all_project: --all (and a person by default) lists the whole workspace; --session one folder", async () => {
    const all = ["workspace/S1/draft.txt", "workspace/S1/mine.png", "workspace/S2/theirs.png", "workspace/shared/look/f.png"];
    expect(paths(await ls({ all: true }))).toEqual(all);
    expect(paths(await ls({}, LOCAL))).toEqual(all);
    expect(paths(await ls({ session: "S2" }))).toEqual(["workspace/S2/theirs.png"]);
    // A session of another project is refused as no such project.
    expect((await fail(workspaceList(deps, agent("S1"), { projectId: "01OTHER0000000000000000000" }))).code).toBe("PROJECT_NOT_FOUND");
  });

  test("ls_registered_flag: placed and referenced on a head is registered; placed only is not", async () => {
    placed("assets/logo-0123456789abcdef.png", { bytes: "LOGO" });
    expect((await ls()).files.find((f) => f.path.endsWith("mine.png"))?.registered).toBe(false);
    heads.add("assets/logo-0123456789abcdef.png");
    const r = await ls();
    expect(r.files.find((f) => f.path.endsWith("mine.png"))?.registered).toBe(true);
    expect(paths(await ls({ registered: true }))).toEqual(["workspace/S1/mine.png"]);
    expect(paths(await ls({ registered: false }))).toEqual(["workspace/S1/draft.txt", "workspace/shared/look/f.png"]);
  });

  test("ls_never_lists_outside_workspace: links are neither listed nor entered; --session is one folder name", async () => {
    const outside = mkdtempSync(join(work, "outside-"));
    writeFileSync(join(outside, "secret.png"), "s");
    linkOrSkip(outside, join(dir, "workspace/S1/out"), true);
    write("assets/x-0123456789abcdef.png", "x");
    expect(paths(await ls({ all: true }))).not.toContain("workspace/S1/out/secret.png");
    expect(paths(await ls({ all: true })).every((p) => p.startsWith("workspace/"))).toBe(true);
    for (const session of ["../assets", "..", "S1/../S2", ""]) {
      expect((await fail(workspaceList(deps, LOCAL, { projectId: P, session }))).details, session).toMatchObject({ field: "session" });
    }
  });
});

test("gc_dry_run_lists works for an agent session too (the card's list comes from it)", async () => {
  session("S1", "running");
  session("S2", "ended");
  write("workspace/S2/a.png", "a");
  expect((await dry({}, agent("S1"))).deletedFiles).toEqual(["workspace/S2/a.png"]);
  expect(GC_AGES.placement).toBe(DAY);
});

describe("committedPaths reads incrementally (#668)", () => {
  type Rec = { rev: number; tx: { ops: unknown[] } };
  type Branch = { id: string; head: number; parent?: string | null; forkSeq?: number };
  const named = (rev: number, path: string): Rec => ({ rev, tx: { ops: [{ op: "asset.add", id: "$a", location: { root: { kind: "project" }, path } }] } });
  /** A history whose branches, records and generations a test moves; each read is logged. */
  const history = () => {
    const h = {
      branches: [{ id: "main", head: 0 }] as Branch[],
      records: new Map<string, Rec[]>([["main", []]]),
      generations: new Map<string, number>(),
      reads: [] as Array<{ branch: string; after: number; got: number }>,
    };
    const commit = (branch: string, path: string) => {
      const rs = h.records.get(branch) ?? [];
      rs.push(named(rs.length + 1, path));
      h.records.set(branch, rs);
      h.branches.find((b) => b.id === branch)!.head = rs.length;
    };
    const src: HistorySource = {
      branches: () => Effect.sync(() => h.branches.map((b) => ({ ...b }))),
      snapshot: () => Effect.die("unused"),
      opsSinceAt: (_p, branch, rev) =>
        Effect.sync(() => {
          const ops = (h.records.get(branch) ?? []).filter((r) => r.rev > rev);
          h.reads.push({ branch, after: rev, got: ops.length });
          return { generation: { incarnation: "i1", n: h.generations.get(branch) ?? 0 }, ops };
        }),
    };
    return { h, commit, src };
  };
  const sorted = (s: Set<string>) => [...s].sort();

  test("a second listing reads only the records after the first's, and sees a commit made since", async () => {
    const { h, commit, src } = history();
    const cache = new CommittedCache();
    for (const n of [1, 2, 3]) commit("main", `assets/a${n}.png`);
    expect(sorted(await run(committedPaths(src, P, dir, cache)))).toEqual(["assets/a1.png", "assets/a2.png", "assets/a3.png"]);
    commit("main", "assets/a4.png");
    expect(sorted(await run(committedPaths(src, P, dir, cache)))).toContain("assets/a4.png");
    await run(committedPaths(src, P, dir, cache));
    expect(h.reads).toEqual([
      { branch: "main", after: 0, got: 3 },
      { branch: "main", after: 3, got: 1 },
      { branch: "main", after: 4, got: 0 },
    ]);
  });

  test("a rewound branch (another generation), a lower head or a moved fork reads the history again; a dropped branch names nothing", async () => {
    const { h, commit, src } = history();
    const cache = new CommittedCache();
    commit("main", "assets/old1.png");
    commit("main", "assets/old2.png");
    h.branches.push({ id: "b2", head: 0, parent: "main", forkSeq: 2 });
    commit("b2", "assets/side.png");
    expect(sorted(await run(committedPaths(src, P, dir, cache)))).toEqual(["assets/old1.png", "assets/old2.png", "assets/side.png"]);
    // An import took main's records out and wrote others at the same revs: another generation.
    h.records.set("main", [named(1, "assets/new1.png"), named(2, "assets/new2.png")]);
    h.generations.set("main", 1);
    h.reads.length = 0;
    expect(sorted(await run(committedPaths(src, P, dir, cache)))).toEqual(["assets/new1.png", "assets/new2.png", "assets/side.png"]);
    expect(h.reads.filter((r) => r.after === 0).map((r) => r.branch).sort()).toEqual(["b2", "main"]);
    // A head below what was read (the generation the same): read again.
    h.records.set("main", [named(1, "assets/new1.png")]);
    h.branches[0]!.head = 1;
    expect(sorted(await run(committedPaths(src, P, dir, cache)))).toEqual(["assets/new1.png", "assets/side.png"]);
    // A branch whose fork moved (another branch under the same id): read again.
    h.branches[1] = { id: "b2", head: 1, parent: "main", forkSeq: 1 };
    h.records.set("b2", [named(1, "assets/other.png")]);
    expect(sorted(await run(committedPaths(src, P, dir, cache)))).toEqual(["assets/new1.png", "assets/other.png"]);
    // A branch no longer listed names nothing.
    h.branches.pop();
    expect(sorted(await run(committedPaths(src, P, dir, cache)))).toEqual(["assets/new1.png"]);
  });

  test("gc's deletion refreshes under the lock from the listing's revs: a commit since the dry run wins", async () => {
    const { h, commit, src } = history();
    const cache = new CommittedCache();
    deps = { ...deps, committedPaths: (id) => committedPaths(src, id, dir, cache) };
    commit("main", "assets/kept.png");
    placed("assets/a-1111111111111111.png", { ageMs: 25 * 3_600_000 });
    const l = await dry();
    expect(l.list.paths).toEqual(["assets/a-1111111111111111.png"]);
    commit("main", "assets/a-1111111111111111.png");
    h.reads.length = 0;
    const done = await gc({ list: l.list });
    expect(done.skipped).toEqual([{ path: "assets/a-1111111111111111.png", reason: "committed" }]);
    expect(existsSync(join(dir, "assets/a-1111111111111111.png"))).toBe(true);
    expect(h.reads).toEqual([{ branch: "main", after: 1, got: 1 }]);
  });
});

describe("committedPaths under concurrent listings and rewinds (#668 review)", () => {
  type Rec = { rev: number; tx: { ops: unknown[] } };
  const named = (rev: number, path: string): Rec => ({ rev, tx: { ops: [{ op: "asset.add", id: "$a", location: { root: { kind: "project" }, path } }] } });
  const fakeOf = () => {
    const h = {
      head: 1,
      records: [named(1, "assets/g0.png")] as Rec[],
      generation: 0,
      hold: undefined as undefined | { held: () => void; release: Promise<void> },
      churn: false,
    };
    const src: HistorySource = {
      branches: () => Effect.sync(() => [{ id: "main", head: h.head }]),
      snapshot: () => Effect.die("unused"),
      opsSinceAt: (_p, _b, rev) =>
        Effect.suspend(() => {
          if (h.churn) h.generation += 1;
          const page = { generation: { incarnation: "i1", n: h.generation }, ops: h.records.filter((r) => r.rev > rev) };
          const hold = rev === 0 ? h.hold : undefined;
          if (hold === undefined) return Effect.succeed(page);
          h.hold = undefined;
          hold.held();
          return Effect.promise(() => hold.release.then(() => page));
        }),
    };
    return { h, src };
  };

  test("two listings across two rewinds never answer an empty set (review blocker)", async () => {
    const { h, src } = fakeOf();
    const cache = new CommittedCache();
    expect([...(await run(committedPaths(src, P, dir, cache)))]).toEqual(["assets/g0.png"]);
    // Rewound to generation 1; listing A's re-read from rev 0 is held once it has read.
    h.generation = 1;
    h.records = [named(1, "assets/g1.png")];
    let release!: () => void;
    const held = new Promise<void>((ok) => {
      h.hold = { held: ok, release: new Promise<void>((r) => (release = r)) };
    });
    const a = Effect.runPromise(committedPaths(src, P, dir, cache));
    await held;
    // Listing B reads it all meanwhile, then another rewind (generation 2) lands.
    expect([...(await run(committedPaths(src, P, dir, cache)))]).toEqual(["assets/g1.png"]);
    h.generation = 2;
    h.records = [named(1, "assets/g2.png")];
    release();
    expect([...(await a)]).toEqual(["assets/g2.png"]);
    expect([...(await run(committedPaths(src, P, dir, cache)))]).toEqual(["assets/g2.png"]);
  });

  test("a history that never settles fails the listing (gc then deletes nothing)", async () => {
    const { h, src } = fakeOf();
    const cache = new CommittedCache();
    await run(committedPaths(src, P, dir, cache));
    h.churn = true;
    const e = await fail(committedPaths(src, P, dir, cache));
    expect(e.code).toBe("HISTORY_REWOUND");
  });
});

describe("emptied folders (#668)", () => {
  const ago = (rel: string, ms: number) => utimesSync(join(dir, rel), (now - ms) / 1000, (now - ms) / 1000);

  test("gc removes the folders it emptied, deepest first; never a session's root, a floor, or a folder it did not empty", async () => {
    session("S1", "ended");
    write("workspace/S1/a/b/x.png", "x");
    write("workspace/S1/a/y.png", "y");
    write("workspace/S1/keep/z.png", "z");
    committed.add("workspace/S1/keep/z.png");
    write("workspace/S1/top.png", "t");
    mkdirSync(join(dir, "workspace/S1/was-empty"), { recursive: true });
    write("workspace/shared/look/old/sub/o.png", "o", 8 * DAY);
    write("workspace/shared/look/new/n.png", "n", 8 * DAY);
    write("workspace/shared/qa/q.json", "q", 8 * DAY);
    // The folders' own times: `old` and its subfolder 8 days, `new` fresh.
    ago("workspace/shared/look/old/sub", 8 * DAY);
    ago("workspace/shared/look/old", 8 * DAY);
    ago("workspace/shared/look", 8 * DAY);
    placed("assets/p-1111111111111111.png", { ageMs: 2 * DAY });
    write(`${STAGING_DIR}/leftover`, "s", 2 * 3_600_000);
    const { listed, done } = await listThenDelete();
    expect(listed.foldersTotal).toBe(0);
    expect(done.deletedFiles).toHaveLength(8);
    expect(done.foldersTotal).toBe(4);
    for (const gone of ["workspace/S1/a", "workspace/shared/look/old"]) expect(existsSync(join(dir, gone)), gone).toBe(false);
    for (const kept of ["workspace/S1", "workspace/S1/keep", "workspace/S1/was-empty", "workspace/shared/look", "workspace/shared/look/new", "workspace/shared/qa", "workspace/shared", "workspace", "assets", STAGING_DIR]) {
      expect(existsSync(join(dir, kept)), kept).toBe(true);
    }
    expect(audits.at(-1)).toMatchObject({ count: 8, folders: 4 });
  });

  test("a session resumed between its files' removal and its folders' keeps its folders", async () => {
    session("S1", "ended");
    write("workspace/S1/a/b/x.png", "x");
    const l = await dry();
    // The entry's check sees it ended; by the folders' turn it runs again.
    let asked = 0;
    deps = { ...deps, session: (id) => ({ ...sessions.get(id)!, status: asked++ === 0 ? "ended" : "running" }) as Session };
    const done = await gc({ list: l.list });
    expect(done.deletedFiles).toEqual(["workspace/S1/a/b/x.png"]);
    expect(done.foldersTotal).toBe(0);
    expect(existsSync(join(dir, "workspace/S1/a/b"))).toBe(true);
  });

  test("a folder that holds something new since the listing stays (the system refuses it), and so do its parents", async () => {
    session("S1", "ended");
    write("workspace/S1/a/b/x.png", "x");
    const l = await dry();
    write("workspace/S1/a/b/new.png", "n");
    const done = await gc({ list: l.list });
    expect(done.deletedFiles).toEqual(["workspace/S1/a/b/x.png"]);
    expect(done.foldersTotal).toBe(0);
    expect(existsSync(join(dir, "workspace/S1/a/b/new.png"))).toBe(true);
  });
});

test("spill_removed_with_session_gc: a plugin command's spilled data (read-only) goes with its ended session's files (8J Task 3)", async () => {
  session("S1", "ended");
  const spilled = await writeSpill(join(dir, "workspace", "S1"), "look-01j0", JSON.stringify({ rows: "y".repeat(20_000) }));
  expect(spilled).toMatchObject({ file: "plugin-data/look-01j0.json" });
  const { listed, done } = await listThenDelete();
  expect(listed.deletedFiles).toContain("workspace/S1/plugin-data/look-01j0.json");
  expect(done.deletedFiles).toContain("workspace/S1/plugin-data/look-01j0.json");
  expect(existsSync(join(dir, "workspace", "S1", "plugin-data"))).toBe(false);
});

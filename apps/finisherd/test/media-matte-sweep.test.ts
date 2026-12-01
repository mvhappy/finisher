// The orphan matte sweep at project open (#363 phase 2, `media/matte-sweep.ts`), over a real
// project engine: an unreferenced `assets/matte-<blake3>.mp4` old enough is removed; one any
// record names (any branch, an archived one, an undone record) is kept, so is a young one, and
// any doubt (here a broken sole-writer chain) keeps every file. The sweep runs in the matte
// hook's per-project turn and under the commit lock, so it never races either; a failure is
// logged and never fails the open that started it. Calls right after the open wait for the
// sweep: none fails with ENGINE_BUSY because of it.
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import type { FinError } from "@finisher/contracts";
import type { BranchCreated } from "@finisher/core-types";
import { blake3Hex, testHooks } from "@finisher/fin-node";
import { Effect, Exit, Scope } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { finError } from "../src/errors.ts";
import { MATTE_HOOK_TIMEOUT_S, mediaMatteEncodeKind } from "../src/jobs/kinds/media.matteEncode.ts";
import { MATTE_SWEEP_MIN_AGE_S, makeMatteSweep, type MatteSweepDeps } from "../src/media/matte-sweep.ts";
import { matteTurn } from "../src/media/matte-turn.ts";
import type { RootDirs } from "../src/media/roots.ts";
import { makeProjectRegistry, type ProjectRegistryShape, type RegistryOptions } from "../src/projects.ts";
import { addAsset, tx } from "./support/ndjson-client.ts";

let tmp: string;
let scope: Scope.Closeable | undefined;
const logs: string[] = [];
const log = (m: string): void => void logs.push(m);

/** The sweep's least age in these tests: files a second old are old enough (`matteSweepFloor`). */
const AGE_S = 1;
const aged = (): Promise<void> => new Promise((r) => setTimeout(r, AGE_S * 1000 + 600));

beforeAll(() => testHooks!.matteSweepFloor(AGE_S));
afterAll(() => testHooks!.matteSweepFloor(-1));

beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "fin-matte-sweep-")));
  logs.length = 0;
});

afterEach(async () => {
  if (scope) await Effect.runPromise(Scope.close(scope, Exit.void));
  scope = undefined;
  rmSync(tmp, { recursive: true, force: true, maxRetries: 20, retryDelay: 100 });
});

async function registry(options?: RegistryOptions): Promise<ProjectRegistryShape> {
  scope = Effect.runSync(Scope.make());
  return Effect.runPromise(Scope.provide(scope)(makeProjectRegistry(join(tmp, "sd"), options)));
}

const run = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(e);

/** A content name: the digest `n` repeated. */
const matteName = (n: string): string => `matte-${n.repeat(64)}.mp4`;

/** `assets/<name>` in the project folder `dir`. */
function place(dir: string, name: string): string {
  mkdirSync(join(dir, "assets"), { recursive: true });
  const path = join(dir, "assets", name);
  writeFileSync(path, "matte bytes");
  return path;
}

const sweeper = (r: ProjectRegistryShape, extra: Partial<MatteSweepDeps> = {}) => makeMatteSweep({ projects: r, log, minAgeS: AGE_S, ...extra });

const addMatte = (name: string, placeholder = "$m") => addAsset(placeholder, `assets/${name}`);

async function project(r: ProjectRegistryShape): Promise<{ projectId: string; dir: string }> {
  const dir = join(tmp, "p");
  const { projectId } = await run(r.create(dir, "Demo", "30"));
  return { projectId, dir };
}

describe("the orphan matte sweep at project open (#363)", () => {
  test("its least age is twice the matte hook's time budget", () => {
    expect(MATTE_SWEEP_MIN_AGE_S).toBe(2 * MATTE_HOOK_TIMEOUT_S);
    expect(mediaMatteEncodeKind({ serverData: tmp, projects: {} as never }).hookTimeoutS).toBe(MATTE_HOOK_TIMEOUT_S);
  });

  test("an unreferenced matte older than the least age is removed, and the removal logged", async () => {
    const r = await registry();
    const { projectId, dir } = await project(r);
    const orphan = place(dir, matteName("a"));
    const other = place(dir, "clip.mp4");
    await aged();
    const report = await sweeper(r).atOpen(projectId);
    expect(report).toMatchObject({ outcome: "swept", doubts: [], removed: [{ name: matteName("a") }] });
    expect(existsSync(orphan)).toBe(false);
    expect(existsSync(other)).toBe(true);
    expect(logs.join("\n")).toContain("removed 1 unreferenced matte file");
  });

  test("a matte any record names is kept: main, a child branch, an archived branch, an undone record", async () => {
    const r = await registry();
    const { projectId, dir } = await project(r);
    const files = ["1", "2", "3", "4", "5"].map((n) => place(dir, matteName(n)));
    await run(r.commit(projectId, tx("m1", 0, [addMatte(matteName("1"))])));
    const branch = async (txId: string, name: string) => ((await run(r.history(projectId, "branchCreate", { projectId, txId, author: "test", name, from: "main" }))) as BranchCreated).branchInfo.id;
    const child = await branch("b1", "child");
    await run(r.commit(projectId, { ...tx("c1", (await run(r.snapshot(projectId, child))).rev, [addMatte(matteName("2"))]), branch: child }));
    const gone = await branch("b2", "gone");
    await run(r.commit(projectId, { ...tx("g1", (await run(r.snapshot(projectId, gone))).rev, [addMatte(matteName("3"))]), branch: gone }));
    await run(r.history(projectId, "branchSet", { projectId, txId: "s1", author: "test", branch: gone, archived: true }));
    await run(r.commit(projectId, tx("m2", (await run(r.snapshot(projectId, "main"))).rev, [addMatte(matteName("4"))])));
    await run(r.history(projectId, "undo", { projectId, txId: "u1", author: "test", branch: "main" }));
    await aged();
    const report = await sweeper(r).atOpen(projectId);
    expect(report).toMatchObject({ outcome: "swept", referenced: 4, removed: [{ name: matteName("5") }] });
    // Named on main, on a child branch, on an archived branch, by an undone record: kept.
    expect(files.map((f) => existsSync(f))).toEqual([true, true, true, true, false]);
  });

  test("a matte younger than the least age is kept (the production age)", async () => {
    const r = await registry();
    const { projectId, dir } = await project(r);
    const young = place(dir, matteName("a"));
    const report = await sweeper(r, { minAgeS: undefined }).atOpen(projectId);
    expect(report).toMatchObject({ outcome: "none", candidates: 1, young: 1, removed: [] });
    expect(existsSync(young)).toBe(true);
  });

  test("any doubt keeps every file: a broken sole-writer chain", async () => {
    const r = await registry();
    const { projectId, dir } = await project(r);
    const orphans = ["a", "b"].map((n) => place(dir, matteName(n)));
    await run(r.close(projectId));
    const db = new DatabaseSync(join(tmp, "sd", "projects", projectId, "project.fdb"));
    db.prepare("INSERT INTO meta (key, value) VALUES ('soleWriterEpoch', 'broken') ON CONFLICT(key) DO UPDATE SET value = excluded.value").run();
    db.close();
    await run(r.open(dir));
    await aged();
    const report = await sweeper(r).atOpen(projectId);
    expect(report?.outcome).toBe("kept");
    expect(report?.doubts).toContain("otherWriter");
    for (const f of orphans) expect(existsSync(f)).toBe(true);
  });

  describe("on sync storage, only the mattes this server placed (owner decision 2026-11-26)", () => {
    /** `bytes` placed as the matte hook places them: recorded in this server's database first. */
    const placeOwn = async (r: ProjectRegistryShape, projectId: string, dir: string, bytes: string): Promise<string> => {
      mkdirSync(join(dir, "assets"), { recursive: true });
      const tmp = join(dir, "assets", ".job.tmp");
      writeFileSync(tmp, bytes);
      const { name } = await run(r.on<{ name: string }>(projectId, (e) => e.placeMatte(tmp, join(dir, "assets"))));
      rmSync(tmp, { force: true });
      return join(dir, "assets", name);
    };
    /** Reopens the project as storage the store takes for a sync folder. */
    const onSync = async (r: ProjectRegistryShape, projectId: string, dir: string): Promise<void> => {
      await run(r.close(projectId));
      const file = join(dir, "finisher.project.json");
      writeFileSync(file, JSON.stringify({ ...(JSON.parse(readFileSync(file, "utf8")) as object), storageOverride: "sync:dropbox" }));
      await run(r.open(dir));
    };

    test("an own-placed orphan old enough is removed; another machine's matte is kept", async () => {
      const r = await registry();
      const { projectId, dir } = await project(r);
      await onSync(r, projectId, dir);
      const own = await placeOwn(r, projectId, dir, "own matte");
      const theirs = place(dir, matteName("b"));
      await aged();
      const report = await sweeper(r).atOpen(projectId);
      expect(report).toMatchObject({ outcome: "swept", doubts: [], unrecorded: 1, removed: [{ name: basename(own) }] });
      expect(existsSync(own)).toBe(false);
      expect(existsSync(theirs)).toBe(true);
      // Only another machine's: kept, and the report says why.
      expect(await sweeper(r).atOpen(projectId)).toMatchObject({ outcome: "kept", doubts: ["storageNotLocal"], unrecorded: 1 });
      expect(existsSync(theirs)).toBe(true);
    });

    test("another machine's byte-identical matte is reused but never recorded, so never swept", async () => {
      const r = await registry();
      const { projectId, dir } = await project(r);
      await onSync(r, projectId, dir);
      const theirs = place(dir, `matte-${blake3Hex(Buffer.from("own matte"))}.mp4`);
      writeFileSync(theirs, "own matte");
      expect(await placeOwn(r, projectId, dir, "own matte")).toBe(theirs);
      await aged();
      expect(await sweeper(r).atOpen(projectId)).toMatchObject({ outcome: "kept", doubts: ["storageNotLocal"], unrecorded: 1, removed: [] });
      expect(existsSync(theirs)).toBe(true);
    });

    test("an own-placed matte a committed asset.add names is kept", async () => {
      const r = await registry();
      const { projectId, dir } = await project(r);
      await onSync(r, projectId, dir);
      const own = await placeOwn(r, projectId, dir, "own matte");
      await run(r.commit(projectId, tx("m1", (await run(r.snapshot(projectId, "main"))).rev, [addMatte(basename(own))])));
      await aged();
      const report = await sweeper(r).atOpen(projectId);
      expect(report?.removed).toEqual([]);
      expect(existsSync(own)).toBe(true);
    });

    test("any other doubt still keeps an own-placed file: a broken sole-writer chain", async () => {
      const r = await registry();
      const { projectId, dir } = await project(r);
      await onSync(r, projectId, dir);
      const own = await placeOwn(r, projectId, dir, "own matte");
      await run(r.close(projectId));
      const db = new DatabaseSync(join(tmp, "sd", "projects", projectId, "project.fdb"));
      db.prepare("UPDATE meta SET value = 'broken' WHERE key = 'soleWriterEpoch'").run();
      db.close();
      await run(r.open(dir));
      await aged();
      const report = await sweeper(r).atOpen(projectId);
      expect(report?.outcome).toBe("kept");
      expect(report?.doubts).toEqual(expect.arrayContaining(["otherWriter", "storageNotLocal"]));
      expect(existsSync(own)).toBe(true);
    });
  });

  test("the sweep waits for a matte hook's turn of the project", async () => {
    const r = await registry();
    const { projectId, dir } = await project(r);
    const orphan = place(dir, matteName("a"));
    await aged();
    let release = (): void => undefined;
    const hook = Effect.runPromise(matteTurn(projectId, Effect.promise(() => new Promise<void>((res) => (release = res)))));
    const swept = sweeper(r).atOpen(projectId);
    await new Promise((res) => setTimeout(res, 500));
    // The hook may still place, reuse and commit this file: untouched until its turn ends.
    expect(existsSync(orphan)).toBe(true);
    release();
    await hook;
    expect((await swept)?.removed).toHaveLength(1);
    expect(existsSync(orphan)).toBe(false);
  });

  test("the sweep runs under the commit lock: a commit waits for it, it waits for a commit", async () => {
    const r = await registry();
    const { projectId } = await project(r);
    const order: string[] = [];
    let release = (): void => undefined;
    const held = run(r.locked(projectId, () => new Promise<string>((res) => (release = () => res("null")))));
    const commit = run(r.commit(projectId, tx("m1", 0, [addAsset()]))).then(() => void order.push("commit"));
    await new Promise((res) => setTimeout(res, 300));
    expect(order).toEqual([]);
    release();
    await held;
    await commit;
    expect(order).toEqual(["commit"]);
    // And the sweep reaches the engine only through `locked`.
    const calls: string[] = [];
    const spy: Pick<ProjectRegistryShape, "locked"> = { locked: (id, f) => (calls.push(id), r.locked(id, f)) };
    await makeMatteSweep({ projects: spy, log, minAgeS: AGE_S }).atOpen(projectId);
    expect(calls).toEqual([projectId]);
  });

  /**
   * A registry whose sweep at the open of `armed` holds the engine `HOLD_MS` (longer than any
   * caller's ENGINE_BUSY retries); `started()` answers when its locked call began, `sweptAt()`
   * when its engine call settled. The open may itself land in the sweep under load (#782), so a
   * test that needs calls during the sweep issues them once `started()` has answered.
   */
  const HOLD_MS = 1500;
  async function heldSweep(options: RegistryOptions = {}, gate = false) {
    let armed: string | undefined;
    let swept: Promise<unknown> | undefined;
    let sweptAt = Number.POSITIVE_INFINITY;
    let begin: (at: number) => void = () => {};
    const started = new Promise<number>((res) => (begin = res));
    const timed: Pick<ProjectRegistryShape, "locked"> = {
      locked: (id, f) =>
        r.locked(id, (e) => {
          begin(performance.now());
          return f(e).finally(() => (sweptAt = performance.now()));
        }),
    };
    const r: ProjectRegistryShape = await registry({
      ...options,
      onOpened: (id) => {
        if (id !== armed) return;
        // `gate`: held until the test releases it (#986), not for HOLD_MS.
        if (gate) r.engineOf(id)!.holdNextLongCallForTest();
        else r.engineOf(id)!.delayNextLongCallForTest(HOLD_MS);
        swept = makeMatteSweep({ projects: timed, log, minAgeS: AGE_S }).atOpen(id);
      },
    });
    return { r, arm: (id: string) => void (armed = id), swept: () => swept, started: () => started, sweptAt: () => sweptAt };
  }

  const settle = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(Effect.result(e));
  const timedSettle = async <A>(e: Effect.Effect<A, FinError>) => {
    const out = await settle(e);
    return { out, at: performance.now() };
  };

  test("a write and a read right after the open wait for its sweep, never ENGINE_BUSY", async () => {
    const h = await heldSweep();
    const { projectId, dir } = await project(h.r);
    const orphan = place(dir, matteName("a"));
    await aged();
    await run(h.r.close(projectId));
    h.arm(projectId);
    await run(h.r.open(dir));
    const start = await h.started();
    // As soon as the sweep has the engine, as a user or agent who opens and edits does, and again later.
    const first = timedSettle(h.r.snapshot(projectId, "main"));
    await new Promise((res) => setTimeout(res, 300));
    const write = timedSettle(h.r.commit(projectId, tx("m1", 0, [addAsset()])));
    const read = timedSettle(h.r.snapshot(projectId, "main"));
    const done = [await first, await write, await read];
    expect(await h.swept()).toMatchObject({ outcome: "swept", removed: [{ name: matteName("a") }] });
    expect(existsSync(orphan)).toBe(false);
    for (const { out, at } of done) {
      expect(out).toMatchObject({ _tag: "Success" });
      // They waited for the sweep: each ended after its engine call did, a hold after it began.
      expect(at).toBeGreaterThanOrEqual(h.sweptAt());
      expect(at - start).toBeGreaterThanOrEqual(HOLD_MS - 100);
    }
  });

  test("more calls than the thread pool during a held sweep all succeed, and another project's calls do not stall", async () => {
    // The sweep holds the engine until released (#986: a fixed hold let a loaded run finish the
    // sweep before the other project's call, so the order below came from the clock).
    const h = await heldSweep({}, true);
    const { projectId, dir } = await project(h.r);
    const other = (await run(h.r.create(join(tmp, "q"), "Other", "30"))).projectId;
    await run(h.r.close(projectId));
    h.arm(projectId);
    // The open may itself land in the sweep under load (#782) and then wait for it, so it is
    // awaited after the release below: awaited here, it would wait on a sweep only the test ends.
    const opened = run(h.r.open(dir));
    await h.started();
    const engine = h.r.engineOf(projectId)!;
    while (!engine.longCallHeldForTest()) await new Promise((res) => setImmediate(res));
    // libuv's pool has at most 16 threads (`budgets.json`): a call parked on the engine would hold one.
    const calls = Array.from({ length: 48 }, (_, i) => timedSettle<unknown>(i % 2 === 0 ? h.r.snapshot(projectId, "main") : h.r.status(projectId)));
    await new Promise((res) => setTimeout(res, 200));
    // Another project's call answers while the sweep still holds this one's engine: it does not
    // stall behind the parked calls (if it did, it would never answer, and the test times out).
    const elsewhere = await timedSettle(h.r.snapshot(other, "main"));
    expect(elsewhere.out).toMatchObject({ _tag: "Success" });
    expect(engine.longCallHeldForTest()).toBe(true);
    expect(h.sweptAt()).toBe(Number.POSITIVE_INFINITY);
    const released = performance.now();
    engine.releaseLongCallForTest();
    await opened;
    const done = await Promise.all(calls);
    for (const { out } of done) expect(out).toMatchObject({ _tag: "Success" });
    // The reads waited for the sweep (`status` answers from its cache meanwhile).
    for (const { at } of done.filter((_, i) => i % 2 === 0)) expect(at).toBeGreaterThanOrEqual(released);
    expect(await h.swept()).toBeDefined();
    expect(h.sweptAt()).toBeGreaterThanOrEqual(released);
  });

  test("roots changed during a held sweep reach the engine once it has settled", async () => {
    let dirs: RootDirs = { libraries: {}, folders: {} };
    const h = await heldSweep({ rootDirs: () => dirs });
    const { projectId, dir } = await project(h.r);
    await run(h.r.close(projectId));
    h.arm(projectId);
    // The open may itself land in the sweep under load (#782), so the roots change once the sweep
    // has the engine, not once the open has answered.
    const opened = run(h.r.open(dir));
    await h.started();
    // What the engine accepted: `setRoots` calls that resolved, in order, and when (on the worker, after the sweep).
    const engine = h.r.engineOf(projectId)!;
    const set = engine.setRoots.bind(engine);
    const accepted: Array<{ roots: string; at: number }> = [];
    let reached: () => void = () => {};
    const pushed = new Promise<void>((res) => (reached = res));
    engine.setRoots = (roots: string) => set(roots).then((out) => (accepted.push({ roots, at: performance.now() }), reached(), out));
    // Still the turn the sweep's engine call began in: its settling, a later turn, has not run yet.
    expect(h.sweptAt()).toBe(Number.POSITIVE_INFINITY);
    dirs = { libraries: { lib: join(tmp, "lib") }, folders: {} };
    h.r.rootsChanged?.();
    await pushed;
    await opened;
    await h.swept();
    // Time for a second, unwanted push to land.
    await new Promise((res) => setTimeout(res, 300));
    expect(accepted.map(({ roots }) => (JSON.parse(roots) as { libraries: unknown }).libraries)).toEqual([{ lib: join(tmp, "lib") }]);
    expect(accepted[0]!.at).toBeGreaterThanOrEqual(h.sweptAt());
  });

  test("a call while the sweep at open has the engine waits for it: never its ENGINE_BUSY", async () => {
    let swept: Promise<unknown> | undefined;
    const r: ProjectRegistryShape = await registry({
      onOpened: (id) => {
        // The sweep holds the store 400 ms; the reads below, sent once it has it, land in it.
        r.engineOf(id)!.delayNextLongCallForTest(400);
        swept = sweeper(r).atOpen(id);
      },
    });
    const started = Date.now();
    const { projectId } = await project(r);
    await new Promise((res) => setTimeout(res, 100));
    const [status, snap] = await Promise.all([run(r.status(projectId)), run(r.snapshot(projectId, "main"))]);
    expect(Date.now() - started).toBeGreaterThanOrEqual(350);
    expect(status).toBeDefined();
    expect((snap as { rev: number }).rev).toBe(0);
    expect(await swept).toMatchObject({ outcome: "none" });
  });

  test("a failed sweep is logged and resolves: the open that started it never fails", async () => {
    const failing: Pick<ProjectRegistryShape, "locked"> = { locked: () => Effect.fail(finError("IO_ERROR", "the folder went away", { path: "assets" })) };
    const s = makeMatteSweep({ projects: failing, log, minAgeS: AGE_S });
    let opened = "";
    const r = await registry({ onOpened: (id) => void s.atOpen(id).then(() => (opened = id)) });
    const { projectId } = await project(r);
    await expect(s.atOpen(projectId)).resolves.toBeUndefined();
    await new Promise((res) => setTimeout(res, 100));
    expect(opened).toBe(projectId);
    expect(await run(r.status(projectId))).toBeDefined();
    expect(logs.join("\n")).toMatch(/matte sweep of project .* failed: the folder went away/);
  });

  test("a project closed before its sweep's turn is not reopened by it, and nothing is logged", async () => {
    const r = await registry();
    const { projectId } = await project(r);
    await run(r.close(projectId));
    await expect(sweeper(r).atOpen(projectId)).resolves.toBeUndefined();
    expect(r.engineOf(projectId)).toBeUndefined();
    expect(logs).toEqual([]);
  });
});

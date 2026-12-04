// In-process ProjectRegistry tests (fin-node `test-hooks` build via vitest.config.ts).
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, renameSync, rmSync, statSync, symlinkSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError } from "@finisher/contracts";
import type { ProjectStatusView } from "@finisher/core-types";
import { Engine } from "@finisher/fin-node";
import { Cause, Effect, Exit, Fiber, Scope, Stream } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { toFinError } from "../src/errors.ts";
import { makeProjectRegistry, type ProjectRegistryShape, type RegistryOptions } from "../src/projects.ts";
import { addAsset, tx } from "./support/ndjson-client.ts";
import { DIR_LINK } from "./support/link-or-skip.ts";

let tmp: string;
let scope: Scope.Closeable | undefined;

beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-registry-"));
});

afterEach(async () => {
  if (scope) await Effect.runPromise(Scope.close(scope, Exit.void));
  scope = undefined;
  // On Windows a late engine's files may still be closing (EPERM for a moment, #710).
  rmSync(tmp, { recursive: true, force: true, maxRetries: 20, retryDelay: 100 });
});

/**
 * The user's move of a folder. Windows refuses it (`EPERM`) for a moment after an engine wrote in
 * it (a closing handle, a scanner, #861), as Explorer would; the move is tried again for 2 s there.
 */
function move(from: string, to: string): void {
  for (let i = 0; ; i++) {
    try {
      renameSync(from, to);
      return;
    } catch (e) {
      const code = (e as NodeJS.ErrnoException).code;
      if (process.platform !== "win32" || i >= 40 || !(code === "EPERM" || code === "EACCES" || code === "EBUSY")) throw e;
      Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 50);
    }
  }
}

async function registry(options?: RegistryOptions): Promise<ProjectRegistryShape> {
  scope = Effect.runSync(Scope.make());
  return Effect.runPromise(Scope.provide(scope)(makeProjectRegistry(join(tmp, "sd"), options)));
}

const run = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(e);
const failure = (e: Effect.Effect<unknown, FinError>): Promise<FinError> => Effect.runPromise(Effect.flip(e));

describe("ProjectRegistry", () => {
  test("a subscriber far behind a small sliding hub still gets every rev once, in order", async () => {
    const r = await registry({ hubCapacity: 4 });
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    await run(r.commit(projectId, tx("tx-0", 0, [addAsset("$a0")])));

    const N = 40;
    const collected = Effect.runFork(
      r.subscribe(projectId, "main", 1).pipe(
        // A slow consumer: the hub (capacity 4) overflows and drops the oldest items.
        Stream.mapEffect((c) => Effect.as(Effect.sleep("15 millis"), c.rev)),
        Stream.take(N),
        Stream.runCollect,
      ),
    );
    await new Promise((res) => setTimeout(res, 20));
    for (let i = 1; i <= N; i++) await run(r.commit(projectId, tx(`tx-${i}`, i, [addAsset(`$a${i}`)])));
    const revs = await Effect.runPromise(Fiber.join(collected));
    expect(revs).toEqual(Array.from({ length: N }, (_, i) => i + 2));
  });

  test("onRootsChanged: a project opened or closed and a roots change tell the plugin host's scrub (#697)", async () => {
    let told = 0;
    const r = await registry({ onRootsChanged: () => void told++ });
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    expect(told).toBe(1);
    expect((await run(r.close(projectId))).closed).toBe(true);
    expect(told).toBe(2);
    r.rootsChanged?.();
    expect(told).toBe(3);
  });

  test("open checks the project it was told to expect, before registering it (review of Task 5, H2)", async () => {
    const r = await registry();
    const [dirA, dirB] = [join(tmp, "a"), join(tmp, "b")];
    const a = (await run(r.create(dirA, "A", "30"))).projectId;
    const b = (await run(r.create(dirB, "B", "30"))).projectId;
    // Open here already: the folder's engine is not the expected project.
    expect(await failure(r.open(dirB, false, { projectId: a }))).toMatchObject({ code: "PROJECT_NOT_FOUND", details: { reason: "changed" } });
    await Effect.runPromise(Scope.close(scope!, Exit.void));
    scope = undefined;
    const r2 = await registry();
    // Loaded from disk: refused before it is registered (its lease is not kept).
    expect(await failure(r2.open(dirB, false, { projectId: a }))).toMatchObject({ code: "PROJECT_NOT_FOUND", details: { reason: "changed" } });
    expect(r2.isOpen(b)).toBe(false);
    // Attach-only answers only from an engine open here.
    expect((await failure(r2.open(dirA, false, { projectId: a, attachOnly: true }))).code).toBe("PROJECT_NOT_FOUND");
    expect(r2.isOpen(a)).toBe(false);
    expect((await run(r2.open(dirA, false, { projectId: a }))).projectId).toBe(a);
    expect((await run(r2.open(dirA, false, { projectId: a, attachOnly: true }))).projectId).toBe(a);
  });

  test("opening the same dir twice (even concurrently) yields one engine", async () => {
    const r = await registry();
    const dir = join(tmp, "p");
    const { projectId } = await run(r.create(dir, "Demo", "30"));
    const engine = r.engineOf(projectId);
    const [a, b] = await Promise.all([run(r.open(dir)), run(r.open(`${dir}/.`))]);
    expect(a.projectId).toBe(projectId);
    expect(b.projectId).toBe(projectId);
    expect(r.engineOf(projectId)).toBe(engine);
  });

  test("create retries with one idemKey (even concurrent) share one writable engine", async () => {
    const r = await registry();
    const dir = join(tmp, "p");
    const [a, b] = await Promise.all([run(r.create(dir, "Demo", "30", "k1")), run(r.create(dir, "Demo", "30", "k1"))]);
    expect(b.projectId).toBe(a.projectId);
    const engine = r.engineOf(a.projectId);
    // A later retry is answered by the open engine.
    expect((await run(r.create(`${dir}/.`, "Demo", "30", "k1"))).projectId).toBe(a.projectId);
    expect(r.engineOf(a.projectId)).toBe(engine);
    // The kept engine holds the lease: it can commit.
    await run(r.commit(a.projectId, tx("tx-0", 0, [addAsset("$a0")])));
    expect((await failure(r.create(dir, "Other", "30", "k1"))).code).toBe("IDEM_KEY_REUSED");
    expect((await failure(r.create(dir, "Demo", "30", "k2"))).code).toBe("PROJECT_EXISTS");
    expect((await failure(r.create(dir, "Demo", "30"))).code).toBe("PROJECT_EXISTS");
  });

  test("a dead engine is evicted and the project reopens on the next call", async () => {
    const r = await registry();
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    await run(r.commit(projectId, tx("tx-1", 0, [addAsset()])));
    const engine = r.engineOf(projectId)!;
    await engine.panicForTest().catch(() => undefined);

    const dead = await failure(r.snapshot(projectId, "main"));
    expect(dead.code).toBe("ENGINE_CLOSED");
    expect(r.engineOf(projectId)).toBeUndefined();

    const snap = await run(r.snapshot(projectId, "main"));
    expect(snap.rev).toBe(1);
    expect(r.engineOf(projectId)).not.toBe(engine);
  });

  test("a non-panic INTERNAL keeps the engine and its subscribers (NODE-1)", async () => {
    const r = await registry();
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    await run(r.commit(projectId, tx("tx-1", 0, [addAsset("$a1")])));
    const engine = r.engineOf(projectId)!;
    const got = Effect.runFork(r.subscribe(projectId, "main", 1).pipe(Stream.take(1), Stream.runCollect));
    await new Promise((res) => setTimeout(res, 50));
    // A call that fails in JS (a bad argument, an answer that does not parse): INTERNAL, no panic.
    const bad = await failure(r.onBranch(projectId, "main", () => Promise.reject(new TypeError("bad argument"))));
    expect(bad.code).toBe("INTERNAL");
    const garbled = await failure(r.onBranch(projectId, "main", () => Promise.resolve("not json")));
    expect(garbled.code).toBe("INTERNAL");
    expect(r.engineOf(projectId)).toBe(engine);
    await run(r.commit(projectId, tx("tx-2", 1, [addAsset("$a2")])));
    expect([...(await Effect.runPromise(Fiber.join(got)))].map((c) => c.rev)).toEqual([2]);
  });

  test("a panic's INTERNAL evicts the engine and ends its subscribers (NODE-1)", async () => {
    const r = await registry();
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    await run(r.commit(projectId, tx("tx-1", 0, [addAsset("$a1")])));
    const got = Effect.runFork(Stream.runCollect(r.subscribe(projectId, "main", 1)));
    await new Promise((res) => setTimeout(res, 50));
    const panic = await failure(r.onBranch(projectId, "main", (e) => e.panicForTest().then(() => "null")));
    expect(panic).toMatchObject({ code: "INTERNAL", details: { panicked: true } });
    expect(r.engineOf(projectId)).toBeUndefined();
    const ended = await Effect.runPromise(Effect.flip(Fiber.join(got)));
    expect(ended).toMatchObject({ code: "ENGINE_CLOSED", details: { reason: "evicted" } });
  });

  test("opening a moved project takes it on at its new folder, writable, its streams going on (review #32)", async () => {
    const r = await registry();
    const [from, to] = [join(tmp, "a"), join(tmp, "b")];
    const { projectId } = await run(r.create(from, "Demo", "30"));
    await run(r.commit(projectId, tx("tx-0", 0, [addAsset("$a0")])));
    const old = r.engineOf(projectId);
    const ops = Effect.runFork(r.subscribe(projectId, "main", 1).pipe(Stream.take(1), Stream.runCollect));
    const seen: Array<{ type: string; fromRev?: number }> = [];
    const events = Effect.runFork(r.events(projectId).pipe(Stream.runForEach((e) => Effect.sync(() => seen.push(e as never)))));
    while (seen.length === 0) await new Promise((res) => setTimeout(res, 20));
    move(from, to);
    expect((await run(r.open(to))).projectId).toBe(projectId);
    expect(r.engineOf(projectId)).not.toBe(old);
    expect(r.dirOf(projectId)).toBe(to);
    expect(r.indexedDirOf(projectId)).toBe(to);
    // Writable at once (the old engine, whose folder went, had lost its lease); the op stream
    // goes on. (Before the test hook's rewind below: it announces generation 1 without the store
    // reaching it, so a record written after it would be older history, read from the log.)
    await run(r.commit(projectId, tx("tx-1", 1, [addAsset("$a1")])));
    expect((await Effect.runPromise(Fiber.join(ops))).map((c) => c.rev)).toEqual([2]);
    // The events subscriber goes on and hears the new engine.
    r.engineOf(projectId)!.emitRewoundForTest("main", 7);
    while (!seen.some((e) => e.type === "rewound")) await new Promise((res) => setTimeout(res, 20));
    expect(seen.find((e) => e.type === "rewound")).toMatchObject({ fromRev: 7 });
    expect(events.pollUnsafe()).toBeUndefined();
    // A link to the new folder is the same project, the same engine.
    symlinkSync(to, join(tmp, "link"), DIR_LINK);
    const now = r.engineOf(projectId);
    expect((await run(r.open(join(tmp, "link")))).projectId).toBe(projectId);
    expect(r.engineOf(projectId)).toBe(now);
    await run(r.commit(projectId, tx("tx-2", 2, [addAsset("$a2")])));
  });

  test("knownDirs lists every project the server knows, and follows a move (review 7D codexo-14 S1)", async () => {
    const r = await registry();
    const [from, to, other] = [join(tmp, "a"), join(tmp, "b"), join(tmp, "c")];
    const { projectId } = await run(r.create(from, "Demo", "30"));
    await run(r.create(other, "Other", "30"));
    expect([...r.knownDirs()].sort()).toEqual([from, other].sort());
    move(from, to);
    await run(r.open(to));
    expect(r.dirOf(projectId)).toBe(to);
    expect([...r.knownDirs()].sort()).toEqual([to, other].sort());
    // After a restart, before any open: the control store's index still names them.
    await Effect.runPromise(Scope.close(scope!, Exit.void));
    const again = await registry();
    expect([...again.knownDirs()].sort()).toEqual([to, other].sort());
  });
  test("a moved project is taken on when another project now sits at its old folder (review #32)", async () => {
    const r = await registry();
    const [from, to] = [join(tmp, "a"), join(tmp, "b")];
    const { projectId } = await run(r.create(from, "Demo", "30"));
    move(from, to);
    const other = (await run(r.create(from, "Other", "30"))).projectId;
    expect((await run(r.open(to))).projectId).toBe(projectId);
    expect(r.dirOf(projectId)).toBe(to);
    await run(r.commit(projectId, tx("tx-0", 0, [addAsset("$a0")])));
    await run(r.commit(other, tx("tx-o", 0, [addAsset("$o")])));
  });

  test("two paths to a moved project's new folder, opened at once, share one writable engine (review #32)", async () => {
    const r = await registry();
    const [from, to, link] = [join(tmp, "a"), join(tmp, "b"), join(tmp, "link")];
    const { projectId } = await run(r.create(from, "Demo", "30"));
    move(from, to);
    symlinkSync(to, link, DIR_LINK);
    const [x, y] = await Promise.all([run(r.open(to)), run(r.open(link))]);
    expect([x.projectId, y.projectId]).toEqual([projectId, projectId]);
    await run(r.commit(projectId, tx("tx-0", 0, [addAsset("$a0")])));
  });

  test("a copy whose original is still there is refused; the engine stays at the original (review #32)", async () => {
    const r = await registry();
    const [from, copy] = [join(tmp, "a"), join(tmp, "copy")];
    const { projectId } = await run(r.create(from, "Demo", "30"));
    const engine = r.engineOf(projectId);
    cpSync(from, copy, { recursive: true });
    // fin-store refuses the copy (it is the original's to keep); the engine stays as it was.
    expect((await failure(r.open(copy))).code).toBe("PROJECT_COPY");
    expect(r.engineOf(projectId)).toBe(engine);
    expect(r.dirOf(projectId)).toBe(from);
    await run(r.commit(projectId, tx("tx-0", 0, [addAsset("$a0")])));
  });

  test("a project.events subscriber that falls behind its buffer ends WATCH_LAGGING (review #38)", async () => {
    const r = await registry({ hubCapacity: 2 });
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    const engine = r.engineOf(projectId)!;
    const got: unknown[] = [];
    // Paused on its first item (the status) while four rewinds arrive.
    const paused = Effect.runFork(
      r.events(projectId).pipe(
        Stream.mapEffect((e) => Effect.as(got.length === 0 ? Effect.sleep("600 millis") : Effect.void, e)),
        Stream.runForEach((e) => Effect.sync(() => got.push(e))),
      ),
    );
    await new Promise((res) => setTimeout(res, 200));
    for (let i = 1; i <= 4; i++) engine.emitRewoundForTest("main", i);
    const exit = await Effect.runPromise(Fiber.await(paused));
    expect(Exit.isFailure(exit) ? toFinError(Cause.squash(exit.cause)) : undefined).toMatchObject({
      code: "WATCH_LAGGING",
      details: { projectId, buffer: 2 },
    });
    // Nothing after the gap was handed on as if none had been lost.
    expect(got.filter((e) => (e as { type: string }).type === "rewound")).toEqual([]);
  });

  test("events emitted before project.events read its status are not replayed after it (review #39)", async () => {
    const r = await registry();
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    const engine = r.engineOf(projectId)!;
    // Queued for the JS thread before the subscriber reads the status: that status covers them.
    engine.emitRewoundForTest("main", 1);
    engine.emitRewoundForTest("main", 2);
    // Up to the first rewind: a new project's own status changes (its `busy` ending, which under
    // load comes after the status is read, #401) may come before it, and are not what is tested.
    const upTo = Effect.runFork(
      r.events(projectId).pipe(
        Stream.takeUntil((e) => e.type === "rewound"),
        Stream.runCollect,
      ),
    );
    await new Promise((res) => setTimeout(res, 300));
    engine.emitRewoundForTest("main", 9);
    const items = (await Effect.runPromise(Fiber.join(upTo))) as ReadonlyArray<{ type: string; fromRev?: number }>;
    expect(items[0]?.type).toBe("status");
    expect(items.filter((e) => e.type !== "status")).toMatchObject([{ type: "rewound", fromRev: 9 }]);
  });

  // #762: the engine's `rebuilt` event (a manual rebuild here; a seed rebuild's swap too) reaches
  // `onRebuilt`, which runs the media file work a `CATCHING_UP` branch skipped (media/wiring.ts).
  test("a rebuild calls onRebuilt with the project", async () => {
    const rebuilt: string[] = [];
    const r = await registry({ onRebuilt: (id) => rebuilt.push(id) });
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    expect(rebuilt).toEqual([]);
    await run(r.rebuild(projectId));
    for (let i = 0; i < 100 && rebuilt.length === 0; i++) await new Promise((res) => setTimeout(res, 50));
    expect(rebuilt).toEqual([projectId]);
  });

  // #620: `agent.note`'s root. A project opened here, even one closed since (idle or by
  // project.close), answers from the root recorded when it opened: it is not reopened (no
  // engine, lease or onOpened). One never opened here is opened, and a failed open is that
  // open's error, never `undefined` ("not open on this server").
  test("rootOf answers a closed project from its recorded root and passes a failed open's error through", async () => {
    const opened: string[] = [];
    const r = await registry({ onOpened: (id) => opened.push(id) });
    const dir = join(tmp, "p");
    const { projectId } = await run(r.create(dir, "Demo", "30"));
    await new Promise((res) => setTimeout(res, 0));
    expect(opened).toEqual([projectId]);
    expect((await run(r.close(projectId))).closed).toBe(true);
    const root = await run(r.rootOf(projectId));
    expect(root?.real).toBe(realpathSync(dir));
    expect(r.engineOf(projectId), "not reopened").toBeUndefined();
    await new Promise((res) => setTimeout(res, 0));
    expect(opened).toEqual([projectId]);
    // A fresh registry over the same server data (a restarted server), the project's database a
    // folder: the open's own error, as it is.
    await Effect.runPromise(Scope.close(scope!, Exit.void));
    scope = undefined;
    const db = join(tmp, "sd", "projects", projectId, "project.fdb");
    rmSync(db);
    mkdirSync(db);
    const r2 = await registry();
    const failed = await failure(r2.rootOf(projectId));
    expect(failed.code).toBe("IO_ERROR");
  });

  // #626: the root recorded is the folder the engine opened. A folder replaced (or removed)
  // after the engine opened it, before the root is taken, fails the open once the engine has
  // closed: nothing registered, no root. A retry at once, the original back at the path, opens
  // writable. The lease is per folder (`main`'s, `.finisher/leases/main.json`): the failed engine's close
  // releases the record of the folder it opened, wherever that went, and never the record of
  // the folder now at the path (#629; through the folder's handle on Linux and macOS).
  const swapOnce = (at: string, swap: () => void) => {
    let armed = true;
    return async (d: string) => {
      if (d !== at || !armed) return;
      armed = false;
      swap();
    };
  };
  const closedProject = async (dir: string) => {
    const engine = await Engine.create(join(tmp, "sd"), dir, "Demo", "30");
    await engine.close();
    return engine.projectId;
  };
  const ino = (dir: string) => statSync(dir, { bigint: true }).ino;
  /** The body of `dir`'s `main` lease record (`.finisher/leases/main.json`), `undefined` when it has none. */
  const lease = (dir: string): { serverId: string; epoch: number; released?: boolean } | undefined => {
    const file = join(dir, ".finisher", "leases", "main.json");
    if (!existsSync(file)) return undefined;
    const text = readFileSync(file, "utf8");
    return JSON.parse(text.slice(0, text.indexOf("\n")));
  };
  const releasedThroughHandle = process.platform === "linux" || process.platform === "darwin";

  test("a project folder replaced while it opens fails the open and records no root; a retry opens writable", async () => {
    const [dir, copy, original] = [join(tmp, "p"), join(tmp, "copy"), join(tmp, "original")];
    const projectId = await closedProject(dir);
    cpSync(dir, copy, { recursive: true }); // The same project id in another folder.
    const originalIno = ino(dir);
    const copied = lease(copy);
    const r = await registry({
      openedForTest: swapOnce(dir, () => {
        move(dir, original);
        move(copy, dir);
      }),
    });
    const failed = await failure(r.open(dir));
    expect(failed).toMatchObject({ code: "PROJECT_NOT_FOUND", details: { dir, projectId, reason: "changed" } });
    expect(lease(dir)).toEqual(copied); // The copy's record is not the failed engine's to release.
    // The failed engine took no lease (leases are taken on demand, U2 stage 3 Task 6): the
    // original's record is as the close left it.
    expect(lease(original)).toEqual(copied);
    expect(r.isOpen(projectId)).toBe(false);
    expect(r.engineOf(projectId)).toBeUndefined();
    move(dir, copy);
    move(original, dir);
    expect((await run(r.open(dir))).projectId).toBe(projectId);
    expect(await run(r.rootOf(projectId))).toMatchObject({ real: realpathSync(dir), ino: originalIno });
    await run(r.commit(projectId, tx("tx-0", 0, [addAsset("$a0")])));
  });

  test("a project folder removed while it opens fails the open; put back, it opens writable", async () => {
    const [dir, away] = [join(tmp, "p"), join(tmp, "away")];
    const projectId = await closedProject(dir);
    const closed = lease(dir);
    const r = await registry({ openedForTest: swapOnce(dir, () => move(dir, away)) });
    expect(await failure(r.open(dir))).toMatchObject({ code: "PROJECT_NOT_FOUND", details: { dir, projectId, reason: "changed" } });
    expect(r.isOpen(projectId)).toBe(false);
    // The failed engine took no lease (leases are taken on demand, U2 stage 3 Task 6), so it
    // has nothing to release, through a handle or not: the record is as the close left it, on
    // every platform (#861).
    expect(lease(away)).toEqual(closed);
    move(away, dir);
    expect((await run(r.open(dir))).projectId).toBe(projectId);
    await run(r.commit(projectId, tx("tx-0", 0, [addAsset("$a0")])));
  });

  test("create trusts a folder it made as it is after; an existing folder replaced during create fails it", async () => {
    const r0 = await registry();
    const made = join(tmp, "made");
    const { projectId } = await run(r0.create(made, "Made", "30"));
    expect(await run(r0.rootOf(projectId))).toMatchObject({ real: realpathSync(made), ino: ino(made) });
    await Effect.runPromise(Scope.close(scope!, Exit.void));
    scope = undefined;
    const dir = join(tmp, "existing");
    mkdirSync(dir);
    const r = await registry({
      openedForTest: swapOnce(dir, () => {
        move(dir, join(tmp, "created"));
        mkdirSync(dir);
      }),
    });
    expect(await failure(r.create(dir, "Demo", "30"))).toMatchObject({ code: "PROJECT_NOT_FOUND", details: { dir, reason: "changed" } });
    expect(r.knownDirs()).not.toContain(dir);
    expect(lease(join(tmp, "created"))?.released).toBe(releasedThroughHandle || undefined);
    expect(lease(dir)).toBeUndefined();
  });

  test("a moved project whose new folder is replaced while it reopens is left closed there, its streams ended", async () => {
    const [from, to, aside] = [join(tmp, "a"), join(tmp, "b"), join(tmp, "aside")];
    const r = await registry({
      openedForTest: swapOnce(to, () => {
        move(to, aside);
        mkdirSync(to);
      }),
    });
    const { projectId } = await run(r.create(from, "Demo", "30"));
    await run(r.commit(projectId, tx("tx-0", 0, [addAsset("$a0")])));
    // The subscriber is live once its backlog (rev 1) came: on the hub, past its first reads.
    // One still reading when the project closes reopens it at the replaced folder instead
    // (NODE-9) and fails with that open's PROJECT_NOT_FOUND (#1110).
    let liveNow = (): void => undefined;
    const live = new Promise<void>((res) => (liveNow = res));
    const ops = Effect.runFork(Effect.flip(r.subscribe(projectId, "main", 0).pipe(Stream.tap(() => Effect.sync(liveNow)), Stream.runDrain)));
    await Promise.race([live, Effect.runPromise(Fiber.await(ops))]);
    // The commit is exported (2 s after it) before the move, so the order of the two is not
    // the host's (#1110): an export landing first would let the old engine's close release.
    const exported = (s: ProjectStatusView) => s.branches.every((b) => b.exportedThrough === b.head);
    while (!exported(await run(r.status(projectId)))) await new Promise((res) => setTimeout(res, 50));
    move(from, to);
    expect(await failure(r.open(to))).toMatchObject({ code: "PROJECT_NOT_FOUND", details: { dir: to, projectId, reason: "changed" } });
    expect(await Effect.runPromise(Fiber.join(ops))).toMatchObject({ code: "ENGINE_CLOSED", details: { reason: "closed" } });
    // Nothing was left unexported, so the old engine's close released its lease (spec 4
    // §3.5), through the folder's handle where it went (Linux and macOS), and the reopen at the
    // new folder took none (the restart shortcut takes one only for unexported rows): the
    // record is the old engine's, and nothing was made at the path.
    expect(lease(aside)).toMatchObject({ epoch: 1 });
    expect(lease(aside)?.released).toBe(releasedThroughHandle || undefined);
    expect(lease(to)).toBeUndefined();
    expect(r.engineOf(projectId)).toBeUndefined();
    expect([r.isOpen(projectId), r.dirOf(projectId)]).toEqual([true, to]);
    rmSync(to, { recursive: true });
    move(aside, to);
    expect((await run(r.open(to))).projectId).toBe(projectId);
    await run(r.commit(projectId, tx("tx-1", 1, [addAsset("$a1")])));
  });

  test("an engine that finishes opening after shutdown started is closed, not registered", async () => {
    const dir = join(tmp, "p");
    await (await Engine.create(join(tmp, "sd"), dir, "Demo", "30")).close();
    const r = await registry();
    // Engine.open runs on the libuv pool; shutdown begins before it resolves.
    const pending = run(r.open(dir));
    await Effect.runPromise(Scope.close(scope!, Exit.void));
    scope = undefined;
    const late = await pending.then(
      () => undefined,
      (e: FinError) => e,
    );
    expect(late?.code).toBe("SERVER_SHUTTING_DOWN");
    expect((await failure(r.open(dir))).code).toBe("SERVER_SHUTTING_DOWN");
  });
});

describe("commit locks per branch (U2 stage 3 Task 10)", () => {
  const settle = (ms = 200) => new Promise((res) => setTimeout(res, ms));
  /**
   * Until `write` stops at the step `holdNextWritePhaseForTest` armed. No deadline (the test's
   * timeout guards a hang): a write that ends without stopping there fails here at once (#1014).
   */
  async function heldUntil(e: Engine, write: Promise<unknown>, what: string): Promise<void> {
    let ended = false;
    void write.then(
      () => (ended = true),
      () => (ended = true),
    );
    while (!e.writePhaseHeldForTest()) {
      if (ended) throw new Error(`${what} ended without stopping at its held step`);
      await settle(5);
    }
  }

  type Status = { branches: { branch: string; head: number; exportedThrough: number }[]; leases: Record<string, unknown> };
  const status = async (e: Engine): Promise<Status> => JSON.parse(await e.status()) as Status;

  /** A project with `main` written and a branch `side` whose lease the engine let go. */
  async function twoBranches(r: ProjectRegistryShape): Promise<{ projectId: string; side: string; e: Engine }> {
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    await run(r.commit(projectId, tx("t0", 0, [addAsset("$a0")])));
    const made = await run(r.history(projectId, "branchCreate", { projectId, txId: "b1", author: "test", name: "side", from: "main" }));
    const side = made.branchInfo.id;
    const e = r.engineOf(projectId)!;
    // Every poll takes the lease of a branch with rows to export (an export is a write), and a
    // write to a branch held already has no acquisition for the hold to stop (#1014): `side`'s
    // rows are exported (2 s after its write) before its lease goes, so only the write under
    // test takes it again.
    const exported = (s: Status) => s.branches.some((b) => b.branch === side && b.exportedThrough === b.head);
    while (!exported(await status(e))) await settle(50);
    e.releaseLeaseForTest(side);
    expect((await status(e)).leases[side]).toBeUndefined();
    return { projectId, side, e };
  }

  test("two clients on two branches both get their lock at once", async () => {
    const r = await registry();
    const { projectId, side, e } = await twoBranches(r);
    e.holdNextWritePhaseForTest("acquire");
    // By name: it resolves to `side`'s id, whose lock it holds while its phase is held.
    const held = run(r.commit(projectId, { ...tx("w1", 2, [addAsset("$w1", "media/w1.mov")]), branch: "side" }));
    await heldUntil(e, held, "the write on side");
    const other = await run(r.commit(projectId, tx("m1", 1, [addAsset("$m1", "media/m1.mov")])));
    expect(other.rev).toBe(2);
    e.releaseWritePhaseForTest();
    expect((await held).rev).toBe(3);
    expect(side).toMatch(/^br1_/);
  });

  test("two clients on one branch are serial, and the second's baseRev rebase sees the first", async () => {
    const r = await registry();
    const { projectId, side, e } = await twoBranches(r);
    e.holdNextWritePhaseForTest("acquire");
    const first = run(r.commit(projectId, { ...tx("w1", 2, [addAsset("$w1", "media/w1.mov")]), branch: side }));
    await heldUntil(e, first, "the first write");
    let secondDone = false;
    // The same branch by name: the same lock.
    const second = run(r.commit(projectId, { ...tx("w2", 2, [addAsset("$w2", "media/w2.mov")]), branch: "side" })).then((c) => ((secondDone = true), c));
    await settle();
    expect(secondDone).toBe(false);
    e.releaseWritePhaseForTest();
    const [a, b] = await Promise.all([first, second]);
    expect([a.rev, b.rev]).toEqual([3, 4]);
    expect(b.tx.baseRev).toBe(3);
  });

  test("a name resolved while the registry's own long call runs still keys its branch's lock (review O1)", async () => {
    const r = await registry();
    const { projectId, side, e } = await twoBranches(r);
    e.holdNextWritePhaseForTest("fence");
    e.delayNextLongCallForTest(400);
    const long = run(r.locked(projectId, (en) => en.verify()));
    await settle(50);
    // By name, while the engine is busy with the registry's long call.
    const first = run(r.commit(projectId, { ...tx("w1", 2, [addAsset("$w1", "media/w1.mov")]), branch: "side" }));
    await long;
    await heldUntil(e, first, "the write by name");
    let secondDone = false;
    // By id: the same branch, so the same lock.
    const second = run(r.commit(projectId, { ...tx("w2", 2, [addAsset("$w2", "media/w2.mov")]), branch: side })).then((c) => ((secondDone = true), c));
    await settle();
    expect(secondDone).toBe(false);
    e.releaseWritePhaseForTest();
    const [a, b] = await Promise.all([first, second]);
    expect([a.rev, b.rev]).toEqual([3, 4]);
  });

  test("a close waits for a branch's write in flight (the project lock)", async () => {
    const r = await registry();
    const { projectId, side, e } = await twoBranches(r);
    e.holdNextWritePhaseForTest("fence");
    const held = run(r.commit(projectId, { ...tx("w1", 2, [addAsset("$w1", "media/w1.mov")]), branch: side }));
    await heldUntil(e, held, "the write");
    let closed = false;
    const closing = run(r.close(projectId)).then((c) => ((closed = c.closed), c));
    await settle();
    expect(closed).toBe(false);
    e.releaseWritePhaseForTest();
    expect((await held).rev).toBe(3);
    expect((await closing).closed).toBe(true);
  });
});

describe("toFinError", () => {
  test("passes through fin-node codes only", () => {
    const fin = Object.assign(new Error("conflict"), { code: "CONFLICT", details: { a: 1 }, fix: "retry", finNode: true });
    expect(toFinError(fin)).toMatchObject({ code: "CONFLICT", details: { a: 1 }, fix: "retry" });

    const enoent = Object.assign(new Error("no such file"), { code: "ENOENT" });
    expect(toFinError(enoent)).toMatchObject({ code: "INTERNAL", details: { cause: "ENOENT" } });
    const sqlite = Object.assign(new Error("database is locked"), { code: "ERR_SQLITE_ERROR" });
    expect(toFinError(sqlite)).toMatchObject({ code: "INTERNAL", details: { cause: "ERR_SQLITE_ERROR" } });
    expect(toFinError("boom")).toMatchObject({ code: "INTERNAL" });
  });
});

// U2 stage 3 Task 11 (spec 4 §4.9.3 "Bound sessions"): a session's binding keeps its project
// open and binds the branch on each engine the project opens on.
describe("session bindings", () => {
  const until = async (what: string, ok: () => boolean, ms = 10_000) => {
    const end = Date.now() + ms;
    while (!ok()) {
      if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
      await new Promise((r) => setTimeout(r, 10));
    }
  };

  test("a bound project is not idle-closed; once its last binding goes, it is", async () => {
    const r = await registry({ idleCloseMs: 40 });
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    const first = await run(r.bind(projectId, "main"));
    const second = await run(r.bind(projectId, "main"));
    expect(r.engineOf(projectId)!.bindingsForTest("main")).toBe(2);
    await new Promise((res) => setTimeout(res, 300));
    expect(r.engineOf(projectId)).toBeDefined();
    first.release();
    first.release();
    expect(r.engineOf(projectId)!.bindingsForTest("main")).toBe(1);
    await new Promise((res) => setTimeout(res, 300));
    expect(r.engineOf(projectId), "one binding left").toBeDefined();
    second.release();
    await until("the idle close", () => r.engineOf(projectId) === undefined);
  });

  test("a binding binds again on the engine a reopen opens", async () => {
    const r = await registry({ idleCloseMs: 0 });
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    const bound = await run(r.bind(projectId, "main"));
    expect((await run(r.close(projectId))).closed).toBe(true);
    await run(r.status(projectId));
    const engine = r.engineOf(projectId)!;
    await until("bound on the new engine", () => engine.bindingsForTest("main") === 1);
    bound.release();
    // The count is 1 as soon as the rebind's native call made its binding, which may be before
    // that call has handed it back: such a release lands with the call (`ProjectBindings.add`, #862).
    await until("released", () => engine.bindingsForTest("main") === 0);
  });

  /** A client's long call (`verify`, held 1.5 s) running on `projectId`: the engine reports `busy`. */
  const longCall = async (r: ProjectRegistryShape, projectId: string) => {
    const e = r.engineOf(projectId)!;
    e.delayNextLongCallForTest(1_500);
    const v = run(r.verify(projectId));
    const end = Date.now() + 10_000;
    while (JSON.parse(await e.status()).busy === null) {
      if (Date.now() > end) throw new Error("timed out waiting for the long call");
      await new Promise((res) => setTimeout(res, 20));
    }
    return { e, v };
  };

  test("engine.bind during a client's long call is ENGINE_BUSY", async () => {
    const r = await registry({ idleCloseMs: 0 });
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    const { e, v } = await longCall(r, projectId);
    await expect(e.bind("main")).rejects.toMatchObject({ code: "ENGINE_BUSY" });
    await v;
  });

  test("a bind during a client's long call resolves, and binds once the call is over", async () => {
    const r = await registry({ idleCloseMs: 0 });
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    const { e, v } = await longCall(r, projectId);
    const bound = await run(r.bind(projectId, "main"));
    await v;
    await until("bound after the long call", () => e.bindingsForTest("main") === 1, 5_000);
    // The store counts the retry's binding once its bind runs on the libuv pool, a turn before
    // the registry holds it in JS; a release in that turn is the registry's to apply when it
    // arrives (`#attach`), so the binding goes soon after, not at once (#861: Windows' coarse
    // timers make the poll land in that turn).
    bound.release();
    // (#862 found the same race under load on Linux.)
    await until("released", () => e.bindingsForTest("main") === 0, 5_000);
  });

  test("a release while the bind waits out a long call leaves nothing bound", async () => {
    const r = await registry({ idleCloseMs: 0 });
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    const { e, v } = await longCall(r, projectId);
    const bound = await run(r.bind(projectId, "main"));
    bound.release();
    await v;
    await new Promise((res) => setTimeout(res, 2_500));
    expect(e.bindingsForTest("main")).toBe(0);
  });

  test("an unknown branch is refused and leaves no binding", async () => {
    const r = await registry({ idleCloseMs: 40 });
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    expect((await failure(r.bind(projectId, "nope"))).code).toBe("BRANCH_NOT_FOUND");
    await until("the idle close", () => r.engineOf(projectId) === undefined);
  });
});


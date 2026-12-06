// Storage RPCs (plan 4A Task 15): status, takeover, verify, rebuild, compact, recover,
// acknowledge, tx.get, project.events, generations on commit, and the engine events finisherd
// routes (imports to ops.subscribe, rewinds and rebuilds ending it, ENGINE_BUSY passed through).
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import type { FinError } from "@finisher/contracts";
import type { CommittedTx } from "@finisher/core-types";
import { Effect, Exit, Fiber, PubSub, Scope, Stream } from "effect";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { Channel, follower, Hubs } from "../src/hubs.ts";
import { makeProjectRegistry, type ProjectRegistryShape, type RegistryOptions } from "../src/projects.ts";
import { AgentServer } from "./support/agent-server.ts";
import { deadline, guardMs } from "./support/hang-guard.ts";
import { commit, generationOf, addAsset, connectProved, NdjsonClient, ok, type RunningServer, startServer, tx } from "./support/ndjson-client.ts";

let tmp: string;
const servers: Array<RunningServer | AgentServer> = [];
const clients: NdjsonClient[] = [];
let scope: Scope.Closeable | undefined;

/** The server's own switches: a test server never takes them from the environment the tests run in. */
const SERVER_SWITCHES = ["DO_NOT_TRACK", "FIN_DIAGNOSTICS", "FIN_TRAINING", "FIN_SERVER_DATA"] as const;

beforeEach(() => {
  for (const k of SERVER_SWITCHES) vi.stubEnv(k, undefined);
  tmp = mkdtempSync(join(tmpdir(), "finisherd-storage-"));
});

afterEach(async () => {
  await Promise.all(clients.splice(0).map((c) => c.close().catch(() => undefined)));
  for (const s of servers.splice(0)) await s.stop();
  if (scope) await Effect.runPromise(Scope.close(scope, Exit.void));
  scope = undefined;
  vi.unstubAllEnvs();
  rmSync(tmp, { recursive: true, force: true });
});

/**
 * A `local` client of a fresh server on `<tmp>/<name>`, in this process: what these tests check
 * is the storage RPCs against a server, not the server's process, and a spawned one costs ~1 CPU-s
 * to load the server graph per start. On Windows it is spawned: a server there takes native state
 * the process keeps after its stop (the ACL broker's handles, the token's and threads' DACLs).
 */
async function server(name = "sd"): Promise<NdjsonClient> {
  if (process.platform === "win32") return spawnedServer(name);
  const s = new AgentServer(join(tmp, name));
  s.likeSpawned = true;
  servers.push(s);
  await s.start();
  const c = await connectProved(s);
  clients.push(c);
  return c;
}

/** The same, `node src/main.ts` as a process: for two servers sharing a project's folder. */
async function spawnedServer(name: string): Promise<NdjsonClient> {
  const s = await startServer(join(tmp, name));
  servers.push(s);
  const c = await connectProved(s);
  clients.push(c);
  return c;
}

// A wait on a condition, or a hang check: on a loaded machine it waits as long as the test may
// run (`hang-guard.ts`), so a step slowed by load (an fsync under a saturated disk) is not a failure.
async function until<T>(f: () => T | undefined, ms: number, what: string): Promise<T> {
  const end = deadline(ms);
  for (;;) {
    const v = f();
    if (v !== undefined) return v;
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 50));
  }
}

type Status = {
  leases: Record<string, { state: string; epoch?: number }>;
  beat: { ageServerMs: number | null; check: string | null };
  readOnly: { reason: string } | null;
  busy: unknown;
  branches: { branch: string; rewinds: number; readOnly?: { reason: string; scope: string } }[];
};

describe("storage RPCs", () => {
  test("status/takeover/verify RPCs", async () => {
    const c = await server();
    const dir = join(tmp, "Мій проект");
    const { projectId } = ok<{ projectId: string }>(await c.call("project.create", { dir, name: "Demo", rate: "30" }));
    ok(await commit(c, projectId, tx("tx-1", 0, [addAsset()])));

    const status = ok<Status>(await c.call("project.status", { projectId }));
    // Per branch (U2 stage 3 Task 12): `leases` by branch id and the server's `beat`.
    expect(status.leases.main!.state).toBe("held");
    expect(status).not.toHaveProperty("lease");
    expect(typeof status.beat.ageServerMs).toBe("number");
    expect(status.readOnly).toBeNull();
    expect(status.busy).toBeNull();
    // `branch` is optional (`main`), resolved by name or id; one that does not exist is refused.
    expect(ok<Status>(await c.call("project.takeover", { projectId, confirm: false })).leases.main!.state).toBe("held");
    expect(ok<Status>(await c.call("project.takeover", { projectId, confirm: false, branch: "main" })).leases.main!.state).toBe("held");
    const noBranch = await c.call("project.takeover", { projectId, confirm: false, branch: "no-such" });
    expect(noBranch.ok ? undefined : noBranch.error.code).toBe("BRANCH_NOT_FOUND");
    const report = ok<{ ok: boolean; checks: unknown[] }>(await c.call("project.verify", { projectId }));
    expect(report.ok).toBe(true);
    expect(report.checks.length).toBeGreaterThan(0);
    expect(ok<{ skipReason: unknown }>(await c.call("project.compact", { projectId }))).toHaveProperty("skipReason");
    expect(ok(await c.call("project.recover", { projectId }))).toMatchObject({ groups: [], created: [], committed: [], manual: null });
    expect(ok(await c.call("project.acknowledgeRewind", { projectId, branch: "main", generation: 1 }))).toEqual({ acknowledged: false });
    // A branch name is resolved like snapshot and subscribe do: unknown is an error, not `false`.
    const unknown = await c.call("project.acknowledgeRewind", { projectId, branch: "no-such", generation: 1 });
    expect(unknown.ok ? undefined : unknown.error.code).toBe("BRANCH_NOT_FOUND");
    expect(ok(await c.call("project.acknowledgeSalvage", { projectId, copy: "nope" }))).toEqual({ acknowledged: false });

    // On the wire `tx.get` is tagged (#571): `{kind: "committed", record}` or `{kind: "unseen"}`.
    const got = ok<{ kind: string; record: { rev: number; tx: { txId: string } } }>(await c.call("tx.get", { projectId, txId: "tx-1" }));
    expect([got.kind, got.record.rev, got.record.tx.txId]).toEqual(["committed", 1, "tx-1"]);
    expect(ok(await c.call("tx.get", { projectId, txId: "tx-unknown" }))).toEqual({ kind: "unseen" });

    expect(ok(await c.call("project.close", { projectId }))).toEqual({ closed: true });
    expect(ok(await c.call("project.close", { projectId }))).toEqual({ closed: false });
    expect(ok<Status>(await c.call("project.status", { projectId })).readOnly).toBeNull();

    const missing = await c.call("project.status", { projectId: "nope" });
    expect(missing.ok ? undefined : missing.error.code).toBe("PROJECT_NOT_FOUND");
  });

  test("a commit sent with a stale generation is refused with HISTORY_REWOUND", async () => {
    const c = await server();
    const { projectId } = ok<{ projectId: string }>(await c.call("project.create", { dir: join(tmp, "p"), name: "Demo", rate: "30" }));
    const snap = ok<{ rev: number; generation: { incarnation: string; n: number } }>(
      await c.call("snapshot.get", { projectId, branch: "main" }),
    );
    expect(snap.generation).toEqual({ incarnation: expect.any(String), n: 0 });
    ok(await c.call("tx.commit", { projectId, tx: tx("tx-1", 0, [addAsset()]), generation: snap.generation }));
    const stale = { incarnation: "an-older-database", n: 0 };
    const refused = await c.call("tx.commit", { projectId, tx: tx("tx-2", 1, [addAsset("$b")]), generation: stale });
    expect(refused.ok ? undefined : refused.error.code).toBe("HISTORY_REWOUND");
    // After a rebuild, the generation read before it is stale too.
    ok(await c.call("project.rebuild", { projectId }));
    const old = await c.call("tx.commit", { projectId, tx: tx("tx-3", 1, [addAsset("$c")]), generation: snap.generation });
    expect(old.ok ? undefined : old.error.code).toBe("HISTORY_REWOUND");
  });

  test("ops.subscribe with a stale generation ends at once with HISTORY_REWOUND", async () => {
    const c = await server();
    const { projectId } = ok<{ projectId: string }>(await c.call("project.create", { dir: join(tmp, "p"), name: "Demo", rate: "30" }));
    ok(await commit(c, projectId, tx("tx-1", 0, [addAsset()])));
    const snap = ok<{ rev: number; generation: unknown }>(await c.call("snapshot.get", { projectId, branch: "main" }));
    const revs: number[] = [];
    const live = c.stream("ops.subscribe", { projectId, branch: "main", fromRev: 0, generation: snap.generation }, (v) =>
      revs.push((v as { rev: number }).rev),
    );
    await until(() => (revs.length === 1 ? true : undefined), 5_000, "rev 1");
    c.interrupt(live.id);
    await live.done;
    const stale = c.stream(
      "ops.subscribe",
      { projectId, branch: "main", fromRev: 1, generation: { incarnation: "an-older-database", n: 0 } },
      () => undefined,
    );
    const exit = await stale.done;
    expect(exit.ok ? undefined : exit.error.code).toBe("HISTORY_REWOUND");
    expect(exit.ok ? undefined : exit.error.details).toMatchObject({ branch: "main", rev: 0, reason: "GENERATION" });
  });

  test("events stream emits status on lease change", async () => {
    const c = await server();
    const dir = join(tmp, "p");
    const { projectId } = ok<{ projectId: string }>(await c.call("project.create", { dir, name: "Demo", rate: "30" }));
    // A status item's status is `projectStatus` on the wire (#571).
    const events: Array<{ type: string; projectStatus?: Status }> = [];
    const sub = c.stream("project.events", { projectId }, (v) => events.push(v as (typeof events)[number]));
    const first = await until(() => events[0], 5_000, "the first status");
    expect(first.type).toBe("status");
    expect(first.projectStatus!.leases.main!.state).toBe("held");
    // `main`'s lease record disappears: the next beat's fence pass (≤ 5 s) loses the lease.
    rmSync(join(dir, ".finisher", "leases", "main.json"));
    const lost = await until(
      () => events.find((e) => e.type === "status" && e.projectStatus!.leases.main?.state !== "held"),
      15_000,
      "a status without the lease",
    );
    // Read-only now: this server knows it holds nothing (its own claim is all that is left;
    // other servers see that as held).
    expect(lost.projectStatus!.leases.main!.state).toBe("lost");
    // `main`'s reason (`branches[].readOnly`), not the project's.
    expect(lost.projectStatus!.readOnly).toBeNull();
    expect(lost.projectStatus!.branches.find((b) => b.branch === "main")!.readOnly?.reason).toBe("LEASE_LOST");
    c.interrupt(sub.id);
    await sub.done;
  }, guardMs(30_000));

  // Two servers over one project folder, each its own process as in use: the follower sees the
  // writer's lease and imports its edits across processes.
  test("follower ops.subscribe receives imported edits", async () => {
    const writer = await spawnedServer("sd-writer");
    const follower = await spawnedServer("sd-follower");
    const dir = join(tmp, "shared");
    const { projectId } = ok<{ projectId: string }>(await writer.call("project.create", { dir, name: "Demo", rate: "30" }));
    expect(ok<{ projectId: string }>(await follower.call("project.open", { dir })).projectId).toBe(projectId);
    const status = ok<Status>(await follower.call("project.status", { projectId }));
    expect(status.leases.main!.state).toBe("heldElsewhere");
    expect(status.readOnly).toBeNull();
    expect(status.branches.find((b) => b.branch === "main")!.readOnly?.reason).toBe("LEASE_HELD");

    const revs: number[] = [];
    const generation = await generationOf(follower, projectId);
    const sub = follower.stream("ops.subscribe", { projectId, branch: "main", fromRev: 0, generation }, (v) => revs.push((v as { rev: number }).rev));
    ok(await commit(writer, projectId, tx("tx-1", 0, [addAsset()])));
    ok(await commit(writer, projectId, tx("tx-2", 1, [addAsset("$b")])));
    await until(() => (revs.length >= 2 ? revs : undefined), 15_000, "imported revs");
    expect(revs).toEqual([1, 2]);
    const got = ok<{ kind: string; record: { rev: number } }>(await follower.call("tx.get", { projectId, txId: "tx-2" }));
    expect([got.kind, got.record.rev]).toEqual(["committed", 2]);
    // The follower takes no edits.
    const refused = await commit(follower, projectId, tx("tx-f", 2, [addAsset("$c")]));
    expect(refused.ok ? undefined : refused.error.code).toBe("PROJECT_READ_ONLY");
    follower.interrupt(sub.id);
    await sub.done;
  }, guardMs(30_000));
});

describe("engine events in the registry", () => {
  async function registry(options?: RegistryOptions): Promise<ProjectRegistryShape> {
    scope = Effect.runSync(Scope.make());
    return Effect.runPromise(Scope.provide(scope)(makeProjectRegistry(join(tmp, "sd"), options)));
  }

  /** `exit`, or `undefined` when it has not settled within `ms` (a hang check: `guardMs`). */
  async function within<A>(p: Promise<A>, ms: number): Promise<A | undefined> {
    return Promise.race([p, new Promise<undefined>((r) => setTimeout(() => r(undefined), guardMs(ms)))]);
  }
  const run = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(e);

  const failureOf = (exit: Exit.Exit<unknown, FinError>): FinError | undefined =>
    Exit.isFailure(exit) ? (exit.cause.reasons.find((r) => r._tag === "Fail") as { error: FinError } | undefined)?.error : undefined;

  /** Runs `ops.subscribe` in the background, collecting revs; resolves with its exit. */
  function subscribe(r: ProjectRegistryShape, projectId: string, fromRev: number) {
    const revs: number[] = [];
    const waiters: Array<{ count: number; resolve: () => void; reject: (err: Error) => void }> = [];
    let done: Exit.Exit<unknown, FinError> | undefined;
    const endedEarly = (count: number) => {
      const err = done === undefined ? undefined : failureOf(done);
      return new Error(`subscriber ended after ${revs.length} rev(s) (expected ${count}): ${err === undefined ? String(done) : JSON.stringify(err)}`);
    };
    const fiber = Effect.runFork(
      Stream.runForEach(r.subscribe(projectId, "main", fromRev), (c) =>
        Effect.sync(() => {
          revs.push(c.rev);
          for (let i = waiters.length - 1; i >= 0; i--) {
            const w = waiters[i];
            if (w !== undefined && revs.length >= w.count) {
              waiters.splice(i, 1);
              w.resolve();
            }
          }
        }),
      ),
    );
    const settled = Effect.runPromise(Fiber.await(fiber)).then((exit) => {
      done = exit;
      for (const w of waiters.splice(0)) w.reject(endedEarly(w.count));
      return exit;
    });
    const waitRevs = (count: number): Promise<void> =>
      revs.length >= count
        ? Promise.resolve()
        : done !== undefined
          ? Promise.reject(endedEarly(count))
          : new Promise<void>((resolve, reject) => {
              waiters.push({ count, resolve, reject });
            });
    return { revs, waitRevs, exit: () => settled };
  }

  test("ops.subscribe ends with HISTORY_REWOUND once history it reported is rewound", async () => {
    const r = await registry();
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    for (let i = 0; i < 3; i++) await run(r.commit(projectId, tx(`tx-${i}`, i, [addAsset(`$a${i}`)])));
    const saw = subscribe(r, projectId, 0);
    const behind = subscribe(r, projectId, 0);
    // Wait for both subscribers to report the backlog before emitting the synthetic rewind:
    // emitRewoundForTest does not mutate the store, so a subscriber not yet attached or still
    // reading its backlog would either miss the event or race the revs assertion below (#1244).
    await Promise.all([saw.waitRevs(3), behind.waitRevs(3)]);
    r.engineOf(projectId)!.emitRewoundForTest("main", 2);
    const [sawExit, behindExit] = await Promise.all([saw.exit(), behind.exit()]);
    const e = failureOf(sawExit);
    expect(e?.code).toBe("HISTORY_REWOUND");
    expect(e?.details).toMatchObject({ branch: "main", rev: 2 });
    expect(saw.revs).toEqual([1, 2, 3]);
    expect(behind.revs).toEqual([1, 2, 3]);
    const b = failureOf(behindExit);
    expect(b?.code).toBe("HISTORY_REWOUND");
    expect(b?.details).toMatchObject({ branch: "main", rev: 2 });
  });

  test("a subscriber before the rewound revs carries on", async () => {
    const r = await registry();
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    await run(r.commit(projectId, tx("tx-0", 0, [addAsset("$a0")])));
    // Started at rev 1 and seen rev 2 at most; a rewind from rev 5 does not touch it. The commit
    // comes first: the test hook announces generation 1 without the store reaching it, and a
    // record written after it would be older history, which the stream reads from the log
    // (NODE-6 review fix); a real rewind bumps the store's generation before it is announced.
    const sub = subscribe(r, projectId, 1);
    await new Promise((res) => setTimeout(res, 100));
    await run(r.commit(projectId, tx("tx-1", 1, [addAsset("$a1")])));
    await until(() => (sub.revs.length === 1 ? true : undefined), 5_000, "rev 2");
    r.engineOf(projectId)!.emitRewoundForTest("main", 5);
    const ended = await Promise.race([sub.exit().then(() => true), new Promise((res) => setTimeout(() => res(false), 500))]);
    expect(ended).toBe(false);
    expect(sub.revs).toEqual([2]);
  });

  test("a rebuild ends every subscriber that read a rev, with reason REBUILT", async () => {
    const r = await registry();
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    await run(r.commit(projectId, tx("tx-0", 0, [addAsset("$a0")])));
    const sub = subscribe(r, projectId, 0);
    await until(() => (sub.revs.length === 1 ? true : undefined), 5_000, "rev 1");
    await run(r.rebuild(projectId));
    const e = failureOf(await sub.exit());
    expect(e?.code).toBe("HISTORY_REWOUND");
    expect(e?.details).toMatchObject({ branch: "main", rev: 0, reason: "REBUILT" });
  });

  test("ENGINE_BUSY is passed through and keeps the engine", async () => {
    const r = await registry();
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    const engine = r.engineOf(projectId)!;
    engine.delayNextLongCallForTest(1_500);
    const verifying = run(r.verify(projectId));
    // Wait until the verify has the store (status answers at once, with `busy`).
    for (const end = deadline(5_000); ((await run(r.status(projectId))) as Status).busy === null; ) {
      if (Date.now() > end) throw new Error("the verify never started");
      await new Promise((res) => setTimeout(res, 20));
    }
    const busy = failureOf(await Effect.runPromise(Effect.exit(r.commit(projectId, tx("tx-1", 0, [addAsset()])))));
    expect(busy?.code).toBe("ENGINE_BUSY");
    expect(r.engineOf(projectId)).toBe(engine);
    expect((await verifying) as { ok: boolean }).toMatchObject({ ok: true });
    const status = (await run(r.status(projectId))) as Status;
    expect(status.busy).toBeNull();
  });
  test("a subscriber behind a hub smaller than the burst still ends on a rewind whose marker it lost", async () => {
    const r = await registry({ hubCapacity: 2 });
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    for (let i = 0; i < 3; i++) await run(r.commit(projectId, tx(`tx-${i}`, i, [addAsset(`$a${i}`)])));
    const revs: number[] = [];
    // A slow consumer: the 2-item hub drops the rewind's marker under the burst below.
    const fiber = Effect.runFork(
      r.subscribe(projectId, "main", 0).pipe(
        Stream.mapEffect((c) => Effect.as(Effect.sleep("200 millis"), c.rev)),
        Stream.runForEach((rev) => Effect.sync(() => revs.push(rev))),
      ),
    );
    r.engineOf(projectId)!.emitRewoundForTest("main", 2);
    // The marker is on the hub (events arrive within milliseconds) while the backlog is
    // still being consumed (3 × 200 ms); the commits push it out.
    await new Promise((res) => setTimeout(res, 100));
    for (let i = 3; i < 10; i++) await run(r.commit(projectId, tx(`tx-${i}`, i, [addAsset(`$a${i}`)])));
    const exit = await within(Effect.runPromise(Fiber.await(fiber)), 5_000);
    expect(exit, "the subscriber never ended").toBeDefined();
    expect(failureOf(exit!)?.code).toBe("HISTORY_REWOUND");
    expect(revs.every((rev) => rev <= 3)).toBe(true);
  }, guardMs(15_000));

  /** A subscriber that takes rev 1 and then waits on `gate` before taking anything else. */
  function pausedAfterFirst(r: ProjectRegistryShape, projectId: string) {
    let release!: () => void;
    const gate = new Promise<void>((res) => (release = res));
    const revs: number[] = [];
    const fiber = Effect.runFork(
      Stream.runForEach(r.subscribe(projectId, "main", 0), (c) =>
        Effect.andThen(
          Effect.sync(() => revs.push(c.rev)),
          c.rev === 1 ? Effect.promise(() => gate) : Effect.void,
        ),
      ),
    );
    return { revs, release, exit: () => Effect.runPromise(Fiber.await(fiber)) };
  }

  test("a gap refill after a rebuild ends with HISTORY_REWOUND before any record of the rebuilt database", async () => {
    const r = await registry({ hubCapacity: 2 });
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    await run(r.commit(projectId, tx("tx-0", 0, [addAsset("$a0")])));
    const events: string[] = [];
    Effect.runFork(Stream.runForEach(r.events(projectId), (e) => Effect.sync(() => events.push(e.type))));
    const sub = pausedAfterFirst(r, projectId);
    await until(() => (sub.revs.length === 1 ? true : undefined), 5_000, "rev 1");
    // Revs 2–6 overflow the 2-item hub of the paused subscriber: it will see a gap.
    for (let i = 1; i < 6; i++) await run(r.commit(projectId, tx(`tx-${i}`, i, [addAsset(`$a${i}`)])));
    await run(r.rebuild(projectId));
    await until(() => (events.includes("rebuilt") ? true : undefined), 5_000, "the rebuilt event");
    sub.release();
    const exit = await within(sub.exit(), 5_000);
    expect(exit, "the subscriber never ended").toBeDefined();
    expect(failureOf(exit!)?.code).toBe("HISTORY_REWOUND");
    expect(sub.revs).toEqual([1]);
  });

  // Its time is the store's: `create` and six commits, each synchronous=FULL, took 8–15 s beside
  // a saturated disk (#1007) and 0.15 s alone. The explicit bounds of this file are hang guards,
  // so they take the test timeout as their floor (`guardMs`) and keep their own under strict timing.
  test("a gap refill at a newer generation (a rewind) ends with HISTORY_REWOUND", async () => {
    const r = await registry({ hubCapacity: 2 });
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    await run(r.commit(projectId, tx("tx-0", 0, [addAsset("$a0")])));
    const sub = pausedAfterFirst(r, projectId);
    await until(() => (sub.revs.length === 1 ? true : undefined), 5_000, "rev 1");
    for (let i = 1; i < 6; i++) await run(r.commit(projectId, tx(`tx-${i}`, i, [addAsset(`$a${i}`)])));
    // The branch is rewound before its event reaches the hub: the log answers at generation n + 1.
    const engine = r.engineOf(projectId)!;
    const opsSinceAt = engine.opsSinceAt.bind(engine);
    engine.opsSinceAt = async (branch: string, rev: number) => {
      const read = JSON.parse(await opsSinceAt(branch, rev)) as { generation: { n: number } };
      read.generation.n += 1;
      return JSON.stringify(read);
    };
    sub.release();
    const exit = await within(sub.exit(), 5_000);
    expect(exit, "the subscriber never ended").toBeDefined();
    const e = failureOf(exit!);
    expect(e?.code).toBe("HISTORY_REWOUND");
    expect(e?.details).toMatchObject({ branch: "main", reason: "GENERATION" });
    expect(sub.revs).toEqual([1]);
  }, guardMs(15_000));

  test("an ending is skipped by a subscriber that already read the generation it produces", () => {
    const err = (reason: string): FinError => ({ code: "HISTORY_REWOUND", message: reason, details: {} }) as FinError;
    const channel = new Channel<number>(8);
    // Attached and read after an open that rebuilt the database (incarnation b), before the
    // rebuilt event reached the hub: the ending must not end it.
    const fresh = follower(channel, "main");
    const stale = follower(channel, "main");
    const rewoundLater = follower(channel, "main");
    channel.end(1, err("REBUILT"), { incarnation: "b" });
    channel.end(3, err("REWOUND"), { incarnation: "b", n: 2 });
    channel.publish(7);
    const item = { seq: 2, n: 3, value: 7 };
    expect(fresh(item, 5, { incarnation: "b", n: 2 })).toBeUndefined();
    expect(stale(item, 5, { incarnation: "a", n: 9 })?.message).toBe("REBUILT");
    // Same incarnation, read before the rewind (n 1 < 2) and past its fromRev: ended.
    expect(rewoundLater(item, 5, { incarnation: "b", n: 1 })?.message).toBe("REWOUND");
    // No generation known (project.events): every applicable ending applies.
    expect(follower(channel, "main")({ seq: 3, n: 4, value: 1 }, 5)).toBeUndefined();
  });

  test("the hub publishes every rev, also one below a rev it published before", async () => {
    const hubs = new Hubs(8);
    const committed = (rev: number) => ({ rev, tx: { branch: "main" } }) as unknown as CommittedTx;
    const got = await Effect.runPromise(
      Effect.scoped(
        Effect.gen(function* () {
          const sub = yield* PubSub.subscribe(hubs.acquireOps("p", "main").pubsub);
          // The new history's rev 2 can be published before its rewind is known.
          hubs.publishTx("p", committed(3));
          hubs.publishTx("p", committed(2));
          return yield* PubSub.takeAll(sub);
        }),
      ),
    );
    expect(got.map((i) => i.value?.rev)).toEqual([3, 2]);
  });

  test("an evicted engine ends its subscribers with ENGINE_CLOSED; subscribing again reopens it", async () => {
    const r = await registry();
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    await run(r.commit(projectId, tx("tx-0", 0, [addAsset("$a0")])));
    const sub = subscribe(r, projectId, 0);
    const events = Effect.runFork(Stream.runDrain(r.events(projectId)));
    await until(() => (sub.revs.length === 1 ? true : undefined), 5_000, "rev 1");
    const engine = r.engineOf(projectId)!;
    engine.panicNextTickForTest();
    const exit = await within(sub.exit(), 5_000);
    expect(exit, "the subscriber never ended").toBeDefined();
    expect(failureOf(exit!)?.code).toBe("ENGINE_CLOSED");
    const ev = await within(Effect.runPromise(Fiber.await(events)), 5_000);
    expect(ev && failureOf(ev)?.code).toBe("ENGINE_CLOSED");
    expect(r.engineOf(projectId)).toBeUndefined();
    const again = subscribe(r, projectId, 0);
    await until(() => (again.revs.length === 1 ? true : undefined), 5_000, "rev 1 again");
    expect(r.engineOf(projectId)).not.toBe(engine);
  });

  test("an engine whose store was not reopened after a seed rebuild's swap is evicted; the next call reopens the project (#762)", async () => {
    const r = await registry();
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    await run(r.commit(projectId, tx("tx-0", 0, [addAsset("$a0")])));
    const exported = async () => ((await run(r.status(projectId))) as { branches: { exportedThrough: number }[] }).branches[0]?.exportedThrough === 1;
    for (let end = deadline(10_000); !(await exported()); await new Promise((res) => setTimeout(res, 100))) {
      if (Date.now() > end) throw new Error("tx-0 was never exported");
    }
    // Main's seed differs from the log, as a background replay would record: rebuilt in session.
    const db = new DatabaseSync(join(tmp, "sd", "projects", projectId, "project.fdb"));
    try {
      db.prepare("INSERT INTO meta (key, value) VALUES ('seedDiffers.main', '1') ON CONFLICT(key) DO UPDATE SET value = excluded.value").run();
    } finally {
      db.close();
    }
    const engine = r.engineOf(projectId)!;
    engine.failNextSeedRebuildReconnectForTest();
    engine.setAutoIdleForTest(0);
    await until(() => (r.engineOf(projectId) === undefined ? true : undefined), 20_000, "the eviction");
    expect(((await run(r.snapshot(projectId, "main"))) as { rev: number }).rev).toBe(1);
    expect(r.engineOf(projectId)).not.toBe(engine);
    await run(r.commit(projectId, tx("tx-1", 1, [addAsset("$a1")])));
  }, guardMs(40_000));

  test("an idle engine is closed (lease released) and the next call reopens it", async () => {
    const r = await registry({ idleCloseMs: 300 });
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    await run(r.commit(projectId, tx("tx-0", 0, [addAsset("$a0")])));
    const first = r.engineOf(projectId)!;
    await until(() => (r.engineOf(projectId) === undefined ? true : undefined), 5_000, "the idle close");
    // Still known here with its folder (agents, jobs, device roots); no reopen yet.
    expect(r.isOpen(projectId)).toBe(true);
    expect(r.dirOf(projectId)).toBe(join(tmp, "p"));
    expect(r.openDirs()).toEqual([join(tmp, "p")]);
    // Closed means released (the close wrote a released lease record): the reopened engine's
    // first commit takes it at once, not after the ~60 s staleness wait (leases are taken on
    // demand, U2 stage 3 Task 6).
    expect(((await run(r.snapshot(projectId, "main"))) as { rev: number }).rev).toBe(1);
    expect(r.engineOf(projectId)).not.toBe(first);
    await run(r.commit(projectId, tx("tx-1", 1, [addAsset("$a1")])));
    expect(((await run(r.status(projectId))) as Status).leases.main!.state).toBe("held");
  });

  test("a subscriber, or a long call, keeps an engine from closing idle", async () => {
    const r = await registry({ idleCloseMs: 200 });
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    const engine = r.engineOf(projectId)!;
    const sub = Effect.runFork(Stream.runDrain(r.subscribe(projectId, "main", 0)));
    await new Promise((res) => setTimeout(res, 800));
    expect(r.engineOf(projectId)).toBe(engine);
    await Effect.runPromise(Fiber.interrupt(sub));
    // A long call running past the timeout: still open while it runs.
    engine.delayNextLongCallForTest(1_000);
    const verifying = run(r.verify(projectId));
    await new Promise((res) => setTimeout(res, 700));
    expect(r.engineOf(projectId)).toBe(engine);
    await verifying;
    await until(() => (r.engineOf(projectId) === undefined ? true : undefined), 5_000, "the idle close");
  });

  test("project.close ends the streams with ENGINE_CLOSED; a commit after it reopens the project", async () => {
    const r = await registry({ idleCloseMs: 0 });
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    await run(r.commit(projectId, tx("tx-0", 0, [addAsset("$a0")])));
    const sub = subscribe(r, projectId, 0);
    await until(() => (sub.revs.length === 1 ? true : undefined), 5_000, "rev 1");
    expect(await run(r.close(projectId))).toEqual({ closed: true });
    const e = failureOf(await sub.exit());
    expect(e?.code).toBe("ENGINE_CLOSED");
    expect(e?.details).toMatchObject({ projectId, reason: "closed" });
    expect(r.engineOf(projectId)).toBeUndefined();
    expect(await run(r.close(projectId))).toEqual({ closed: false });
    // Attaching (the chain saw it as open here) reopens it.
    expect(await run(r.open(join(tmp, "p"), false, { projectId, attachOnly: true }))).toEqual({ projectId, rev: 1 });
    expect(r.engineOf(projectId)).toBeDefined();
    expect((await run(r.commit(projectId, tx("tx-1", 1, [addAsset("$a1")])))).rev).toBe(2);
  });

  test("a commit racing project.close reopens the project instead of failing", async () => {
    const r = await registry({ idleCloseMs: 0 });
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    const closing = run(r.close(projectId));
    const commits = await Promise.all([0, 1, 2].map((i) => run(r.commit(projectId, tx(`tx-${i}`, 0, [addAsset(`$a${i}`)])))));
    expect(await closing).toEqual({ closed: true });
    expect(commits.map((c) => c.rev).sort()).toEqual([1, 2, 3]);
  });

  test("a commit queued behind project.close is retried on a reopened engine that holds the lease", async () => {
    const r = await registry({ idleCloseMs: 0 });
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    // A recovery holds the commit lock (and the engine's worker) for a while.
    r.engineOf(projectId)!.delayNextLongCallForTest(800);
    const recovering = run(r.history(projectId, "recover", { projectId }));
    await new Promise((res) => setTimeout(res, 100));
    // The close waits for the lock; the commit resolved the same engine and waits behind it.
    const closing = run(r.close(projectId));
    const committing = run(r.commit(projectId, tx("tx-0", 0, [addAsset("$a0")])));
    await recovering;
    expect(await closing).toEqual({ closed: true });
    // Not ENGINE_CLOSED, and not read-only: the reopen waited for the old engine to let go.
    expect((await committing).rev).toBe(1);
  }, guardMs(15_000));

  test("subscribe beyond head fails BASE_REV_AHEAD", async () => {
    const r = await registry();
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    await run(r.commit(projectId, tx("tx-0", 0, [addAsset("$a0")])));
    const sub = subscribe(r, projectId, 2);
    const e = failureOf(await sub.exit());
    expect(e?.code).toBe("BASE_REV_AHEAD");
    expect(e?.details).toMatchObject({ branch: "main", fromRev: 2, head: 1 });
    expect(sub.revs).toEqual([]);
    // At the head is fine: it just waits.
    const at = subscribe(r, projectId, 1);
    await run(r.commit(projectId, tx("tx-1", 1, [addAsset("$a1")])));
    await until(() => (at.revs.length === 1 ? true : undefined), 5_000, "rev 2");
  });

  test("hub removed after last unsubscribe", async () => {
    const r = await registry();
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    for (let i = 0; i < 3; i++) await run(r.commit(projectId, tx(`tx-${i}`, i, [addAsset(`$a${i}`)])));
    expect(r.hubCount()).toEqual({ ops: 0, events: 0 });
    const fibers = [0, 0].map(() => Effect.runFork(Stream.runDrain(r.subscribe(projectId, "main", 0))));
    const events = Effect.runFork(Stream.runDrain(r.events(projectId)));
    await until(() => (r.hubCount().ops === 1 && r.hubCount().events === 1 ? true : undefined), 5_000, "the hubs");
    await Effect.runPromise(Fiber.interrupt(fibers[0]!));
    expect(r.hubCount().ops).toBe(1);
    await Effect.runPromise(Fiber.interrupt(fibers[1]!));
    await Effect.runPromise(Fiber.interrupt(events));
    expect(r.hubCount()).toEqual({ ops: 0, events: 0 });
    // Commits and engine events with no hub publish nothing and create nothing.
    await run(r.commit(projectId, tx("tx-3", 3, [addAsset("$a3")])));
    r.engineOf(projectId)!.emitRewoundForTest("main", 2);
    await new Promise((res) => setTimeout(res, 100));
    expect(r.hubCount()).toEqual({ ops: 0, events: 0 });
    // A subscriber that arrives after the removal still gets rewinds.
    const again = subscribe(r, projectId, 0);
    await until(() => (again.revs.length === 4 ? true : undefined), 5_000, "the backlog");
    expect(r.hubCount().ops).toBe(1);
    r.engineOf(projectId)!.emitRewoundForTest("main", 2);
    expect(failureOf(await again.exit())?.code).toBe("HISTORY_REWOUND");
    expect(r.hubCount().ops).toBe(0);
  });
});

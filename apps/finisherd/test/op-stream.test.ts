// `ops.subscribe`'s stream (`src/op-stream.ts`): bounded batches and paged reads (NODE-2), the
// generation guard against a write that overtakes its rewind (NODE-6), and a closed project's
// ending (NODE-9). Hub-level cases run on fakes; the rest on a registry (fin-node test build).
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, Generation } from "@finisher/contracts";
import type { CommittedTx } from "@finisher/core-types";
import { Effect, Exit, Fiber, Scope, Stream } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { finError } from "../src/errors.ts";
import { Hubs } from "../src/hubs.ts";
import { BATCH_CHARS, BATCH_RECORDS, engineEvicted, historyRewound, opStream, PAGE_RECORDS, takeBatch } from "../src/op-stream.ts";
import { makeProjectRegistry, type ProjectRegistryShape, type RegistryOptions } from "../src/projects.ts";
import { addAsset, tx } from "./support/ndjson-client.ts";

let tmp: string;
let scope: Scope.Closeable | undefined;

beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-opstream-"));
});

afterEach(async () => {
  if (scope) await Effect.runPromise(Scope.close(scope, Exit.void));
  scope = undefined;
  rmSync(tmp, { recursive: true, force: true });
});

async function registry(options?: RegistryOptions): Promise<ProjectRegistryShape> {
  scope = Effect.runSync(Scope.make());
  return Effect.runPromise(Scope.provide(scope)(makeProjectRegistry(join(tmp, "sd"), options)));
}

const run = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(e);
const sleep = (ms: number) => new Promise((res) => setTimeout(res, ms));
/** A record whose txId names where it came from (`tag`): the hub or the log, old or new history. */
const recAs = (rev: number, tag: string): CommittedTx => ({ ...rec(rev), tx: { txId: `${tag}${rev}`, branch: "main" } }) as unknown as CommittedTx;
const rec = (rev: number, pad = 0): CommittedTx => ({ rev, tx: { txId: `t${rev}`, branch: "main", pad: "x".repeat(pad) }, bindings: {}, diff: { changes: [], shifts: [] } }) as unknown as CommittedTx;

describe("batches (NODE-2)", () => {
  test("a batch holds at most BATCH_RECORDS records and BATCH_CHARS characters; a lone larger record goes alone", () => {
    const many = Array.from({ length: BATCH_RECORDS + 10 }, (_, i) => rec(i + 1));
    expect(takeBatch(many)).toHaveLength(BATCH_RECORDS);
    expect(many).toHaveLength(10);
    const big = Array.from({ length: 10 }, (_, i) => rec(i + 1, 300_000));
    const first = takeBatch(big);
    expect(first.map((c) => c.rev)).toEqual([1, 2, 3]);
    expect(first.reduce((n, c) => n + JSON.stringify(c).length, 0)).toBeLessThanOrEqual(BATCH_CHARS);
    const huge = [rec(1, BATCH_CHARS * 2), rec(2)];
    expect(takeBatch(huge).map((c) => c.rev)).toEqual([1]);
  });

  test("the backlog is read a page at a time and goes out in bounded chunks, every rev once, in order", async () => {
    const r = await registry();
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    const N = BATCH_RECORDS * 2 + 50;
    for (let i = 0; i < N; i++) await run(r.commit(projectId, tx(`tx-${i}`, i, [addAsset(`$a${i}`)])));
    const engine = r.engineOf(projectId)!;
    const limits: Array<number | undefined> = [];
    const opsSinceAt = engine.opsSinceAt.bind(engine);
    engine.opsSinceAt = (branch, rev, limit) => (limits.push(limit), opsSinceAt(branch, rev, limit));
    // Each chunk of the stream is one RPC `Chunk` message (one client `Ack`).
    const sizes: number[] = [];
    await Effect.runPromise(
      r.subscribe(projectId, "main", 0).pipe(
        Stream.chunks,
        Stream.takeUntil((c) => (sizes.push(c.length), sizes.reduce((a, b) => a + b, 0) >= N)),
        Stream.runDrain,
      ),
    );
    expect(sizes.reduce((a, b) => a + b, 0)).toBe(N);
    expect(sizes.every((s) => s >= 1 && s <= BATCH_RECORDS)).toBe(true);
    expect(sizes.length).toBeGreaterThanOrEqual(3);
    // Every read of the log is a page.
    expect(limits.length).toBeGreaterThanOrEqual(Math.ceil(N / PAGE_RECORDS));
    expect(limits.every((l) => l === PAGE_RECORDS)).toBe(true);
    const revs = await Effect.runPromise(r.subscribe(projectId, "main", 0).pipe(Stream.take(N), Stream.map((c) => c.rev), Stream.runCollect));
    expect([...revs]).toEqual(Array.from({ length: N }, (_, i) => i + 1));
  }, 180_000);
});

/**
 * An op stream over a hub and a fake engine at generation `at` with records 1..`head` (txIds
 * `<tag><rev>`, `t` by default). `at` may change under the stream (a rewind).
 */
function fakeStream(at: { generation: Generation; head: number; tag?: string; busy?: number }) {
  const hubs = new Hubs(16);
  const answer = (after: number) => {
    const ops = Array.from({ length: Math.max(0, at.head - after) }, (_, i) => recAs(after + i + 1, at.tag ?? "t")).slice(0, PAGE_RECORDS);
    return JSON.stringify({ generation: at.generation, ops });
  };
  const engine = {
    head: async () => at.head,
    opsSinceAt: async (_b: string, after: number) => {
      // `busy`: that many reads answer ENGINE_BUSY first (a long call holds the store).
      if ((at.busy ?? 0) > 0) {
        at.busy! -= 1;
        throw finError("ENGINE_BUSY", "a long call has the project", { operation: "rebuild", sinceMs: 0 });
      }
      return answer(after);
    },
  } as never;
  const call = <A>(f: (e: never) => Promise<string>) => Effect.tryPromise({ try: async () => JSON.parse(await f(engine)) as A, catch: (e) => e as FinError });
  const deps = {
    hubs,
    resolveBranch: (_p: string, b: string) => Effect.succeed(b),
    on: <A>(_p: string, f: (e: never) => Promise<string>) => call<A>(f),
    onOpen: <A>(_p: string, f: (e: never) => Promise<string>) => call<A>(f),
    released: () => {},
  };
  const seen: number[] = [];
  const ids: string[] = [];
  const fiber = Effect.runFork(Stream.runForEach(opStream(deps as never, "p", "main", at.head, at.generation), (c) => Effect.sync(() => (seen.push(c.rev), ids.push(c.tx.txId)))));
  const ended = () => Effect.runPromise(Effect.flip(Fiber.join(fiber)));
  return { hubs, seen, ids, fiber, ended };
}

describe("a write that overtakes its rewind (NODE-6)", () => {
  const g0 = { incarnation: "i", n: 0 };
  const g1 = { incarnation: "i", n: 1 };

  test("a record written at a generation the subscriber has not seen the ending for ends it before the record", async () => {
    const f = fakeStream({ generation: g0, head: 3 });
    await sleep(50);
    f.hubs.publishTx("p", rec(4), g0);
    await sleep(50);
    expect(f.seen).toEqual([4]);
    // The commit's answer reached the loop first: rev 5 of the history after a rewind (n 1).
    f.hubs.publishTx("p", rec(5), g1);
    // The generations as fin-store's own refusal names them: numbers beside the incarnations.
    const details = { reason: "GENERATION", generation: 1, incarnation: "i", expected: 0, expectedIncarnation: "i" };
    expect(await f.ended()).toMatchObject({ code: "HISTORY_REWOUND", details });
    expect(f.seen).toEqual([4]);
  });

  test("once a rewind it never reported has passed, records of the new generation go on", async () => {
    const f = fakeStream({ generation: g0, head: 3 });
    await sleep(50);
    // Revs from 10 on were rewound: this subscriber (at rev 3) reported none of them.
    f.hubs.rewind("p", "main", 10, historyRewound({ branch: "main", rev: 10 }), g1);
    f.hubs.publishTx("p", rec(4), g1);
    f.hubs.publishTx("p", rec(5), g1);
    await sleep(100);
    expect(f.seen).toEqual([4, 5]);
    await Effect.runPromise(Fiber.interrupt(f.fiber));
  });

  test("records without a generation (imports) and of the read generation are delivered; an older generation's record is read from the log", async () => {
    const at = { generation: g1, head: 0, tag: "log" };
    const f = fakeStream(at);
    await sleep(50);
    f.hubs.publishTx("p", recAs(1, "hub"));
    f.hubs.publishTx("p", recAs(2, "hub"), g1);
    // Rev 3 of the history before the rewind (n 0) reached the hub late: rev 3 now is the log's.
    at.head = 3;
    f.hubs.publishTx("p", recAs(3, "hub"), g0);
    await sleep(100);
    expect(f.ids).toEqual(["hub1", "hub2", "log3"]);
    await Effect.runPromise(Fiber.interrupt(f.fiber));
  });

  test("a record of the old history after a rewind the subscriber passed is replaced by the log's (review repro)", async () => {
    const at = { generation: g0, head: 9, tag: "old" };
    const f = fakeStream(at);
    await sleep(50);
    // Revs from 10 on were rewound (n 1); this subscriber (at rev 9) reported none of them.
    Object.assign(at, { generation: g1, head: 11, tag: "new" });
    f.hubs.rewind("p", "main", 10, historyRewound({ branch: "main", rev: 10 }), g1);
    // The old history's rev 10 reaches the hub after the rewind, then the new history's rev 11.
    f.hubs.publishTx("p", recAs(10, "old"), g0);
    f.hubs.publishTx("p", recAs(11, "new"), g1);
    await sleep(100);
    expect(f.ids).toEqual(["new10", "new11"]);
    await Effect.runPromise(Fiber.interrupt(f.fiber));
  });
});

describe("ENGINE_BUSY on the stream's reads (NODE-3 review)", () => {
  test("a gap fill answered ENGINE_BUSY once is read again, not the stream's end", async () => {
    const g0 = { incarnation: "i", n: 0 };
    const at = { generation: g0, head: 3, busy: 0 };
    const f = fakeStream(at);
    await sleep(50);
    // Rev 4 never reached this subscriber's hub: rev 5 opens a gap, and the first read is busy.
    Object.assign(at, { head: 5, busy: 1 });
    f.hubs.publishTx("p", rec(5), g0);
    await sleep(400);
    expect(f.seen).toEqual([4, 5]);
    expect(at.busy).toBe(0);
    await Effect.runPromise(Fiber.interrupt(f.fiber));
  });
});

describe("a closed project (NODE-9)", () => {
  test("ENGINE_CLOSED {reason: closed} does not tell the client to resubscribe; an eviction does", () => {
    expect(engineEvicted("p", "closed").fix).not.toMatch(/subscribe again \(that reopens it\)/);
    expect(engineEvicted("p", "closed").fix).toMatch(/reopens/);
    expect(engineEvicted("p", "evicted").fix).toBe("read the project again and subscribe again (that reopens it)");
  });

  test("a lagging subscriber's gap fill after project.close does not reopen the project", async () => {
    const r = await registry({ hubCapacity: 2 });
    const { projectId } = await run(r.create(join(tmp, "p"), "Demo", "30"));
    await run(r.commit(projectId, tx("tx-0", 0, [addAsset("$a0")])));
    // A slow consumer: the hub (capacity 2) drops what it cannot hold.
    const fiber = Effect.runFork(r.subscribe(projectId, "main", 1).pipe(Stream.mapEffect((c) => Effect.as(Effect.sleep("1500 millis"), c.rev)), Stream.runCollect));
    await sleep(100);
    for (let i = 1; i <= 8; i++) await run(r.commit(projectId, tx(`tx-${i}`, i, [addAsset(`$a${i}`)])));
    expect((await run(r.close(projectId))).closed).toBe(true);
    expect(await Effect.runPromise(Effect.flip(Fiber.join(fiber)))).toMatchObject({ code: "ENGINE_CLOSED", details: { reason: "closed" } });
    // The gap fill read through the engine open now: nothing reopened the project.
    expect(r.engineOf(projectId)).toBeUndefined();
  }, 60_000);
});


describe("after a rebuild, and a lost notice (#347)", () => {
  const rebuilt = (f: ReturnType<typeof fakeStream>, incarnation: string) =>
    f.hubs.endAll("p", 1, (b) => historyRewound({ branch: b, rev: 1, reason: "REBUILT" }), { incarnation });

  test("after a rebuild it passed, a record of a later rewind it has no marker for ends it before the record", async () => {
    const at = { generation: { incarnation: "a", n: 0 }, head: 0 };
    const f = fakeStream(at);
    await sleep(50);
    rebuilt(f, "b");
    at.generation = { incarnation: "b", n: 0 };
    at.head = 2;
    f.hubs.publishTx("p", rec(1), { incarnation: "b", n: 0 });
    f.hubs.publishTx("p", rec(2), { incarnation: "b", n: 0 });
    await sleep(80);
    expect(f.seen).toEqual([1, 2]);
    // Rev 3 of the history after a rewind (b/1) whose marker has not come.
    f.hubs.publishTx("p", rec(3), { incarnation: "b", n: 1 });
    expect(await f.ended()).toMatchObject({ code: "HISTORY_REWOUND", details: { reason: "GENERATION" } });
    expect(f.seen).toEqual([1, 2]);
  });

  test("the first read after a rebuild pins its generation: a rewind it already read does not end it", async () => {
    const at = { generation: { incarnation: "a", n: 0 }, head: 0 };
    const f = fakeStream(at);
    await sleep(50);
    rebuilt(f, "b");
    at.generation = { incarnation: "b", n: 1 };
    at.head = 2;
    f.hubs.publishTx("p", rec(1), { incarnation: "b", n: 1 });
    f.hubs.publishTx("p", rec(2), { incarnation: "b", n: 1 });
    await sleep(80);
    f.hubs.rewind("p", "main", 5, historyRewound({ branch: "main", rev: 5 }), { incarnation: "b", n: 1 });
    at.head = 3;
    f.hubs.publishTx("p", rec(3), { incarnation: "b", n: 1 });
    await sleep(80);
    expect(f.seen).toEqual([1, 2, 3]);
    await Effect.runPromise(Fiber.interrupt(f.fiber));
  });

});

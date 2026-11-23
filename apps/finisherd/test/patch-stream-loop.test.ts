// The op stream's loop carrying patches (`op-stream.ts` with a `live: false` source, #320 review):
// bounded buffering on catch-up and a rewind already queued on the hub reconciled with a page.
import type { FinError, Generation } from "@finisher/contracts";
import type { CommittedTx } from "@finisher/core-types";
import { Effect, Fiber, Stream } from "effect";
import { describe, expect, test } from "vitest";
import { Hubs } from "../src/hubs.ts";
import { BATCH_CHARS, engineEvicted, historyRewound, opStream, type StreamSource } from "../src/op-stream.ts";

type Patch = { rev: number; txId: string; pad?: string };
const rec = (rev: number) => ({ rev, tx: { txId: `t${rev}`, branch: "main" }, bindings: {}, diff: { changes: [], shifts: [] } }) as unknown as CommittedTx;
const sleep = (ms: number) => new Promise((res) => setTimeout(res, ms));

/** A fake engine whose pages honour `maxBytes` (at least one patch), counted, optionally held. */
type At = { generation: Generation; head: number; pad: number; hold?: Promise<void>; closed?: boolean; afterRead?: (() => void) | undefined; headHold?: Promise<void> | undefined };
function fake(at: At, capacity = 16) {
  const hubs = new Hubs(capacity);
  let reads = 0;
  const source: StreamSource<Patch> = {
    key: "patches",
    live: false,
    page: async (_e, _b, after) => {
      reads += 1;
      // A read started after the engine closed fails; one in flight before it finishes.
      if (at.closed === true) throw engineEvicted("p", "closed");
      await at.hold;
      const patches: Patch[] = [];
      let chars = 0;
      for (let rev = after + 1; rev <= at.head; rev++) {
        const p = { rev, txId: `t${rev}`, pad: "x".repeat(at.pad) };
        const size = JSON.stringify(p).length;
        if (patches.length > 0 && chars + size > BATCH_CHARS) break;
        patches.push(p);
        chars += size;
      }
      const answer = JSON.stringify({ generation: at.generation, patches });
      at.afterRead?.();
      return answer;
    },
  };
  let heads = 0;
  const engine = {
    head: async () => {
      heads += 1;
      await at.headHold;
      return at.head;
    },
  } as never;
  const call = <A>(f: (e: never) => Promise<string>) => Effect.tryPromise({ try: async () => JSON.parse(await f(engine)) as A, catch: (e) => e as FinError });
  const deps = { hubs, resolveBranch: (_p: string, b: string) => Effect.succeed(b), on: <A>(_p: string, f: (e: never) => Promise<string>) => call<A>(f), onOpen: <A>(_p: string, f: (e: never) => Promise<string>) => call<A>(f), released: () => {} };
  return { hubs, source, deps, reads: () => reads, heads: () => heads };
}

describe("patches through the op stream's loop", () => {
  test("catch_up_buffers_about_one_batch_of_bytes_before_the_first_chunk", async () => {
    const g = { incarnation: "i", n: 0 };
    // 600 revs of ~300 KB patches behind: a page holds 3, a batch about 1 MiB.
    const f = fake({ generation: g, head: 600, pad: 300_000 });
    const first = await Effect.runPromise(Stream.runCollect(Stream.take(opStream(f.deps as never, "p", "main", 0, g, f.source), 1)));
    expect([...first].map((p) => p.rev)).toEqual([1]);
    expect(f.reads()).toBeLessThanOrEqual(3);
  });

  test("a rewind beyond what was reported, queued while a page was read, does not end the stream", async () => {
    const g0 = { incarnation: "i", n: 0 };
    const g1 = { incarnation: "i", n: 1 };
    let release!: () => void;
    const at = { generation: g0, head: 9, pad: 0, hold: Promise.resolve() as Promise<void> };
    const f = fake(at);
    const seen: number[] = [];
    const fiber = Effect.runFork(Stream.runForEach(opStream(f.deps as never, "p", "main", 9, g0, f.source), (p) => Effect.sync(() => seen.push(p.rev))));
    await sleep(50);
    // Rev 10 commits; its page read is held while revs from 11 on are rewound (none reported).
    at.hold = new Promise<void>((r) => (release = r));
    at.head = 10;
    f.hubs.publishTx("p", rec(10), g0);
    await sleep(50);
    f.hubs.rewind("p", "main", 11, historyRewound({ branch: "main", rev: 11 }), g1);
    at.generation = g1;
    release();
    await sleep(100);
    expect(seen).toEqual([10]);
    expect(fiber.pollUnsafe()).toBeUndefined();
    await Effect.runPromise(Fiber.interrupt(fiber));
  });

  test("a duplicate notice met while reconciling never lowers how far to read", async () => {
    const g0 = { incarnation: "i", n: 0 };
    const g1 = { incarnation: "i", n: 1 };
    let release!: () => void;
    const at = { generation: g0, head: 9, pad: 0, hold: Promise.resolve() as Promise<void> };
    const f = fake(at);
    const seen: number[] = [];
    const fiber = Effect.runFork(Stream.runForEach(opStream(f.deps as never, "p", "main", 9, g0, f.source), (p) => Effect.sync(() => seen.push(p.rev))));
    await sleep(50);
    at.hold = new Promise<void>((r) => (release = r));
    at.head = 13;
    f.hubs.publishTx("p", rec(13), g0);
    await sleep(50);
    // While revs 10–13 are read: a duplicate notice of rev 10, then a rewind from 14 (none reported).
    f.hubs.publishTx("p", rec(10), g0);
    f.hubs.rewind("p", "main", 14, historyRewound({ branch: "main", rev: 14 }), g1);
    at.generation = g1;
    release();
    await sleep(150);
    expect(seen).toEqual([10, 11, 12, 13]);
    expect(fiber.pollUnsafe()).toBeUndefined();
    await Effect.runPromise(Fiber.interrupt(fiber));
  });

  test("a rewind marker that comes after the page, on a later tick, is still waited for", async () => {
    const g0 = { incarnation: "i", n: 0 };
    const g1 = { incarnation: "i", n: 1 };
    let release!: () => void;
    const at = { generation: g0, head: 9, pad: 0, hold: Promise.resolve() as Promise<void> };
    const f = fake(at);
    const seen: number[] = [];
    const fiber = Effect.runFork(Stream.runForEach(opStream(f.deps as never, "p", "main", 9, g0, f.source), (p) => Effect.sync(() => seen.push(p.rev))));
    await sleep(50);
    at.hold = new Promise<void>((r) => (release = r));
    at.head = 10;
    f.hubs.publishTx("p", rec(10), g0);
    await sleep(50);
    at.generation = g1;
    release();
    // The page (at g1) is back before the marker of the rewind from 11 is published.
    await sleep(30);
    f.hubs.rewind("p", "main", 11, historyRewound({ branch: "main", rev: 11 }), g1);
    await sleep(400);
    expect(seen).toEqual([10]);
    expect(fiber.pollUnsafe()).toBeUndefined();
    await Effect.runPromise(Fiber.interrupt(fiber));
  });

  test("a page at a generation no marker explains ends the patch stream with GENERATION (its fallback)", async () => {
    const g0 = { incarnation: "i", n: 0 };
    const at = { generation: g0, head: 9, pad: 0 };
    const f = fake(at);
    const ended = Effect.runPromise(Effect.flip(Stream.runDrain(opStream(f.deps as never, "p", "main", 9, g0, f.source))));
    await sleep(50);
    at.head = 10;
    at.generation = { incarnation: "i", n: 5 };
    f.hubs.publishTx("p", rec(10), g0);
    expect(await ended).toMatchObject({ code: "HISTORY_REWOUND", details: { reason: "GENERATION" } });
  });

  test("a page its rewind marker accounts for goes out before a later ending on the hub", async () => {
    const g0 = { incarnation: "i", n: 0 };
    const g1 = { incarnation: "i", n: 1 };
    let release!: () => void;
    const at = { generation: g0, head: 9, pad: 0, hold: Promise.resolve() as Promise<void> };
    const f = fake(at);
    const seen: number[] = [];
    const ended = Effect.runPromise(Effect.flip(Stream.runForEach(opStream(f.deps as never, "p", "main", 9, g0, f.source), (p) => Effect.sync(() => seen.push(p.rev)))));
    await sleep(50);
    at.hold = new Promise<void>((r) => (release = r));
    at.head = 10;
    f.hubs.publishTx("p", rec(10), g0);
    await sleep(50);
    // While rev 10 is read: a rewind from 11 (none reported), then the engine closes.
    f.hubs.rewind("p", "main", 11, historyRewound({ branch: "main", rev: 11 }), g1);
    f.hubs.endAll("p", 0, () => engineEvicted("p", "closed"));
    at.generation = g1;
    release();
    expect(await ended).toMatchObject({ code: "ENGINE_CLOSED" });
    expect(seen).toEqual([10]);
  });

  test("a held empty page taken on a replayed marker keeps the rev the hub then named", async () => {
    const g0 = { incarnation: "i", n: 0 };
    const g1 = { incarnation: "i", n: 1 };
    let release!: () => void;
    const at = { generation: g0, head: 9, pad: 0, hold: Promise.resolve() as Promise<void> };
    const f = fake(at, 1);
    const seen: number[] = [];
    const fiber = Effect.runFork(Stream.runForEach(opStream(f.deps as never, "p", "main", 9, g0, f.source), (p) => Effect.sync(() => seen.push(p.rev))));
    await sleep(50);
    at.hold = new Promise<void>((r) => (release = r));
    at.head = 10;
    f.hubs.publishTx("p", rec(10), g0);
    await sleep(50);
    // Rev 10 is rewound: the page comes back empty at g1; the new rev 10's notice displaces the marker.
    at.head = 9;
    at.generation = g1;
    f.hubs.rewind("p", "main", 10, historyRewound({ branch: "main", rev: 10 }), g1);
    f.hubs.publishTx("p", rec(10), g1);
    // The held read saw the log before the new rev 10 was written: it holds none; later reads do.
    (at as At).afterRead = () => {
      at.head = 10;
      (at as At).afterRead = undefined;
    };
    release();
    await sleep(400);
    expect(seen).toEqual([10]);
    await Effect.runPromise(Fiber.interrupt(fiber));
  });

  test("the held page waits through more than one batch of hub items for its marker", async () => {
    const g0 = { incarnation: "i", n: 0 };
    const g1 = { incarnation: "i", n: 1 };
    let release!: () => void;
    const at: { generation: Generation; head: number; pad: number; hold: Promise<void>; closed?: boolean } = { generation: g0, head: 9, pad: 0, hold: Promise.resolve() };
    const f = fake(at, 1024);
    const seen: number[] = [];
    const ended = Effect.runPromise(Effect.flip(Stream.runForEach(opStream(f.deps as never, "p", "main", 9, g0, f.source), (p) => Effect.sync(() => seen.push(p.rev)))));
    await sleep(50);
    at.hold = new Promise<void>((r) => (release = r));
    at.head = 10;
    f.hubs.publishTx("p", rec(10), g0);
    await sleep(50);
    for (let i = 0; i < 300; i++) f.hubs.publishTx("p", rec(10), g0);
    f.hubs.rewind("p", "main", 11, historyRewound({ branch: "main", rev: 11 }), g1);
    f.hubs.endAll("p", 0, () => engineEvicted("p", "closed"));
    at.generation = g1;
    at.closed = true;
    release();
    expect(await ended).toMatchObject({ code: "ENGINE_CLOSED" });
    expect(seen).toEqual([10]);
  });

  test("duplicate notices do not keep a held page waiting: its wait is one bounded budget", async () => {
    const g0 = { incarnation: "i", n: 0 };
    const g2 = { incarnation: "i", n: 2 };
    let release!: () => void;
    const at: At = { generation: g0, head: 9, pad: 0, hold: Promise.resolve() };
    const f = fake(at);
    const seen: number[] = [];
    const fiber = Effect.runFork(Stream.runForEach(opStream(f.deps as never, "p", "main", 9, g0, f.source), (p) => Effect.sync(() => seen.push(p.rev))));
    await sleep(50);
    at.hold = new Promise<void>((r) => (release = r));
    at.head = 10;
    f.hubs.publishTx("p", rec(10), g0);
    await sleep(50);
    // The page comes back at g1; the hub then explains only a later generation (g2, a second
    // rewind past rev 10), so the held page never matches, while old duplicates keep coming.
    at.generation = { incarnation: "i", n: 1 };
    release();
    await sleep(20);
    at.generation = g2;
    f.hubs.rewind("p", "main", 11, historyRewound({ branch: "main", rev: 11 }), g2);
    const dup = setInterval(() => f.hubs.publishTx("p", rec(9), g0), 100);
    await sleep(1_200);
    clearInterval(dup);
    expect(seen).toEqual([10]);
    await Effect.runPromise(Fiber.interrupt(fiber));
  });

  test("a steady flow of old notices does not hold a page past its budget", async () => {
    const g0 = { incarnation: "i", n: 0 };
    let release!: () => void;
    const at: At = { generation: g0, head: 9, pad: 0, hold: Promise.resolve() };
    const f = fake(at);
    const ended = Effect.runPromise(Effect.flip(Stream.runDrain(opStream(f.deps as never, "p", "main", 9, g0, f.source))));
    await sleep(50);
    at.hold = new Promise<void>((r) => (release = r));
    at.head = 10;
    f.hubs.publishTx("p", rec(10), g0);
    await sleep(50);
    // A generation no marker ever explains, while duplicates keep the hub non-empty.
    at.generation = { incarnation: "i", n: 1 };
    const dup = setInterval(() => f.hubs.publishTx("p", rec(9), g0), 2);
    release();
    const result = await Promise.race([ended, sleep(3_000).then(() => "open" as const)]);
    clearInterval(dup);
    expect(result).toMatchObject({ code: "HISTORY_REWOUND", details: { reason: "GENERATION" } });
  });

  for (const live of [true, false]) {
    test(`a commit's notice pushed out of the hub by older ones is still delivered (${live ? "ops" : "patches"}, #347)`, async () => {
      const g0 = { incarnation: "i", n: 0 };
      let release!: () => void;
      const at: At = { generation: g0, head: 9, pad: 0, hold: new Promise<void>((r) => (release = r)) };
      const f = fake(at, 2);
      const seen: number[] = [];
      const fiber = Effect.runFork(Stream.runForEach(opStream(f.deps as never, "p", "main", 9, g0, { ...f.source, live }), (p) => Effect.sync(() => seen.push(p.rev))));
      await sleep(30);
      // While its first read is held: rev 10, then older notices push it out of the 2-slot hub.
      at.head = 10;
      f.hubs.publishTx("p", rec(10), g0);
      for (let i = 0; i < 4; i++) f.hubs.publishTx("p", rec(5), g0);
      // The held read saw the log before rev 10.
      at.head = 9;
      at.afterRead = () => {
        at.head = 10;
        at.afterRead = undefined;
      };
      release();
      await sleep(200);
      expect(seen).toEqual([10]);
      await Effect.runPromise(Fiber.interrupt(fiber));
    });
  }

  test("after a rebuild, a patch of a later rewind without its marker is never sent (#347)", async () => {
    const at: At = { generation: { incarnation: "a", n: 0 }, head: 0, pad: 0 };
    const f = fake(at);
    const seen: number[] = [];
    const ended = Effect.runPromise(Effect.flip(Stream.runForEach(opStream(f.deps as never, "p", "main", 0, at.generation, f.source), (p) => Effect.sync(() => seen.push(p.rev)))));
    await sleep(30);
    f.hubs.endAll("p", 1, (b) => historyRewound({ branch: b, rev: 1, reason: "REBUILT" }), { incarnation: "b" });
    at.generation = { incarnation: "b", n: 0 };
    at.head = 2;
    f.hubs.publishTx("p", rec(2), { incarnation: "b", n: 0 });
    await sleep(80);
    expect(seen).toEqual([1, 2]);
    at.generation = { incarnation: "b", n: 1 };
    at.head = 3;
    f.hubs.publishTx("p", rec(3), { incarnation: "b", n: 1 });
    expect(await ended).toMatchObject({ code: "HISTORY_REWOUND", details: { reason: "GENERATION" } });
    expect(seen).toEqual([1, 2]);
  });

  test("a gap with nothing new in the log costs no page read (#347)", async () => {
    const g0 = { incarnation: "i", n: 0 };
    let release!: () => void;
    const at: At = { generation: g0, head: 9, pad: 0, hold: new Promise<void>((r) => (release = r)) };
    const f = fake(at, 2);
    const fiber = Effect.runFork(Stream.runDrain(opStream(f.deps as never, "p", "main", 9, g0, f.source)));
    await sleep(30);
    for (let i = 0; i < 4; i++) f.hubs.publishTx("p", rec(5), g0);
    release();
    await sleep(150);
    expect(f.reads()).toBe(1);
    // The subscribe's head, then one recovery read of the head.
    expect(f.heads()).toBe(2);
    await Effect.runPromise(Fiber.interrupt(fiber));
  });

  test("a rewind marker that comes during the recovery head read is taken before the log (ops, #347 review)", async () => {
    const g0 = { incarnation: "i", n: 0 };
    const g1 = { incarnation: "i", n: 1 };
    let release!: () => void;
    const at: At = { generation: g0, head: 9, pad: 0, hold: new Promise<void>((r) => (release = r)) };
    const f = fake(at, 2);
    const seen: number[] = [];
    const fiber = Effect.runFork(Stream.runForEach(opStream(f.deps as never, "p", "main", 9, g0, { ...f.source, live: true }), (p) => Effect.sync(() => seen.push(p.rev))));
    await sleep(30);
    // Older notices overflow the hub while the first read is held: a gap, so a recovery head read.
    for (let i = 0; i < 4; i++) f.hubs.publishTx("p", rec(5), g0);
    let headRelease!: () => void;
    at.headHold = new Promise<void>((r) => (headRelease = r));
    release();
    await sleep(30);
    // While that head read is in flight: rev 10 is rewound (none reported) and rewritten at g1.
    f.hubs.rewind("p", "main", 10, historyRewound({ branch: "main", rev: 10 }), g1);
    at.generation = g1;
    at.head = 10;
    at.headHold = undefined;
    headRelease();
    await sleep(150);
    expect(seen).toEqual([10]);
    expect(fiber.pollUnsafe()).toBeUndefined();
    await Effect.runPromise(Fiber.interrupt(fiber));
  });

  test("a rewind marker queued behind a full batch of old notices during the recovery head read is still taken first (ops, #347 review)", async () => {
    const g0 = { incarnation: "i", n: 0 };
    const g1 = { incarnation: "i", n: 1 };
    let release!: () => void;
    const at: At = { generation: g0, head: 9, pad: 0, hold: new Promise<void>((r) => (release = r)) };
    const f = fake(at, 600);
    const seen: number[] = [];
    const fiber = Effect.runFork(Stream.runForEach(opStream(f.deps as never, "p", "main", 9, g0, { ...f.source, live: true }), (p) => Effect.sync(() => seen.push(p.rev))));
    await sleep(30);
    for (let i = 0; i < 700; i++) f.hubs.publishTx("p", rec(5), g0);
    let headRelease!: () => void;
    at.headHold = new Promise<void>((r) => (headRelease = r));
    release();
    await sleep(30);
    // The hub now holds more than one batch: 300 old notices, then the rewind's marker.
    for (let i = 0; i < 300; i++) f.hubs.publishTx("p", rec(5), g0);
    f.hubs.rewind("p", "main", 10, historyRewound({ branch: "main", rev: 10 }), g1);
    at.generation = g1;
    at.head = 10;
    at.headHold = undefined;
    headRelease();
    await sleep(200);
    expect(seen).toEqual([10]);
    expect(fiber.pollUnsafe()).toBeUndefined();
    await Effect.runPromise(Fiber.interrupt(fiber));
  });

  test("a steady flow of old notices does not hold off the recovery read (#347 review)", async () => {
    const g0 = { incarnation: "i", n: 0 };
    let release!: () => void;
    const at: At = { generation: g0, head: 9, pad: 0, hold: new Promise<void>((r) => (release = r)) };
    const f = fake(at, 2);
    const seen: number[] = [];
    const fiber = Effect.runFork(Stream.runForEach(opStream(f.deps as never, "p", "main", 9, g0, { ...f.source, live: true }), (p) => Effect.sync(() => seen.push(p.rev))));
    await sleep(30);
    at.head = 10;
    f.hubs.publishTx("p", rec(10), g0);
    for (let i = 0; i < 4; i++) f.hubs.publishTx("p", rec(5), g0);
    at.head = 9;
    at.afterRead = () => {
      at.head = 10;
      at.afterRead = undefined;
    };
    // Retries of an old commit keep the hub busy from now on.
    const flood = setInterval(() => f.hubs.publishTx("p", rec(5), g0), 0);
    release();
    await sleep(300);
    clearInterval(flood);
    expect(seen).toEqual([10]);
    await Effect.runPromise(Fiber.interrupt(fiber));
  });
});

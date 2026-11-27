// A project's commit locks per branch (U2 stage 3 Task 10, (a′)): different branches run
// together, one branch is serial, a set is taken in id order, the project lock excludes every
// per-branch holder and is not starved, and an interrupted wait leaves nothing held.
import { Deferred, Effect, Fiber } from "effect";
import { describe, expect, test } from "vitest";
import { inIdOrder, makeBranchLocks } from "../src/branch-locks.ts";

/** An effect that notes `name` started, then waits for `gate`. */
const holding = (log: string[], name: string, gate: Deferred.Deferred<void>) =>
  Effect.andThen(
    Effect.sync(() => void log.push(`${name}+`)),
    Effect.andThen(Deferred.await(gate), Effect.sync(() => void log.push(`${name}-`))),
  );

const tick = () => Effect.runPromise(Effect.sleep("5 millis"));

describe("branch locks", () => {
  test("id order: main, then by number and tag, the bare id first", () => {
    expect(inIdOrder(["br10_x7k2", "br2_a1b2", "main", "br2", "br2_a1b2", "other"])).toEqual(["main", "br2", "br2_a1b2", "br10_x7k2", "other"]);
  });

  test("two branches run together; one branch is serial", async () => {
    const locks = makeBranchLocks();
    const log: string[] = [];
    const [a, b, a2] = await Effect.runPromise(Effect.all([Deferred.make<void>(), Deferred.make<void>(), Deferred.make<void>()]));
    const fa = Effect.runFork(locks.branches(["br1_aaaa"])(holding(log, "a", a)));
    const fb = Effect.runFork(locks.branches(["br2_bbbb"])(holding(log, "b", b)));
    const fa2 = Effect.runFork(locks.branches(["br1_aaaa"])(holding(log, "a2", a2)));
    await tick();
    expect(log).toEqual(["a+", "b+"]);
    await Effect.runPromise(Deferred.succeed(a, undefined));
    await tick();
    expect(log).toEqual(["a+", "b+", "a-", "a2+"]);
    await Effect.runPromise(Effect.all([Deferred.succeed(b, undefined), Deferred.succeed(a2, undefined)]));
    await Effect.runPromise(Effect.all([Fiber.join(fa), Fiber.join(fb), Fiber.join(fa2)]));
    expect(locks.busy("br1_aaaa")).toBe(false);
  });

  test("sets named in either order are taken in id order: no deadlock", async () => {
    const locks = makeBranchLocks();
    const runs = Array.from({ length: 50 }, (_, i) =>
      Effect.runFork(locks.branches(i % 2 === 0 ? ["main", "br3_cccc"] : ["br3_cccc", "main"])(Effect.sleep("1 millis"))),
    );
    await Effect.runPromise(Effect.timeout(Effect.all(runs.map(Fiber.join)), "5 seconds"));
  });

  test("the project lock waits for every branch holder, they for it, and it is not starved", async () => {
    const locks = makeBranchLocks();
    const log: string[] = [];
    const [a, p, b] = await Effect.runPromise(Effect.all([Deferred.make<void>(), Deferred.make<void>(), Deferred.make<void>()]));
    const fa = Effect.runFork(locks.branches(["main"])(holding(log, "a", a)));
    await tick();
    const fp = Effect.runFork(locks.project(holding(log, "p", p)));
    await tick();
    // A later branch holder (another branch) waits behind the project lock's waiter.
    const fb = Effect.runFork(locks.branches(["br1_aaaa"])(holding(log, "b", b)));
    await tick();
    expect(log).toEqual(["a+"]);
    await Effect.runPromise(Deferred.succeed(a, undefined));
    await tick();
    expect(log).toEqual(["a+", "a-", "p+"]);
    await Effect.runPromise(Deferred.succeed(p, undefined));
    await tick();
    expect(log).toEqual(["a+", "a-", "p+", "p-", "b+"]);
    await Effect.runPromise(Deferred.succeed(b, undefined));
    await Effect.runPromise(Effect.all([Fiber.join(fa), Fiber.join(fp), Fiber.join(fb)]));
  });

  test("an interrupted wait leaves nothing held", async () => {
    const locks = makeBranchLocks();
    const gate = await Effect.runPromise(Deferred.make<void>());
    const holder = Effect.runFork(locks.branches(["main", "br1_aaaa"])(Deferred.await(gate)));
    await tick();
    const waiter = Effect.runFork(locks.branches(["br1_aaaa"])(Effect.void));
    await tick();
    await Effect.runPromise(Fiber.interrupt(waiter));
    await Effect.runPromise(Deferred.succeed(gate, undefined));
    await Effect.runPromise(Fiber.join(holder));
    expect(locks.busy("br1_aaaa")).toBe(false);
    expect(locks.busy("main")).toBe(false);
    // And the project lock is free again.
    await Effect.runPromise(Effect.timeout(locks.project(Effect.void), "1 second"));
  });

  test("a failing effect releases its locks", async () => {
    const locks = makeBranchLocks();
    await Effect.runPromise(Effect.flip(locks.branches(["main"])(Effect.fail("boom"))));
    await Effect.runPromise(Effect.timeout(locks.project(Effect.void), "1 second"));
    expect(locks.busy("main")).toBe(false);
  });
});

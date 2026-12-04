// A family's refusal right before `start` (8J Task 4 review, round 6, #877): the engine asks the
// family's `usable` (the plugin family's: `program.ts` `jobRow`, the library-stage hold among its
// checks) synchronously before it writes `start`, on the cold path (after the program resolved
// and the worker said `hello`) and the warm one (after the worker was taken and the job's
// preparation yielded). A refusal sends no `start`, and it is deterministic: no retry.
import { afterEach, expect, test } from "vitest";
import { stageHeldError } from "../src/library/stage-hold.ts";
import { closeTestEngines, testEngine } from "./support/jobs.ts";

afterEach(closeTestEngines);

const HELD = stageHeldError({ library: "L", stage: "analyze:acme.net:t" }, "needsPerson");

test("cold_revoked_between_program_and_hello_starts_nothing", { timeout: 60_000 }, async () => {
  let revoked = false;
  const t = await testEngine({
    testKinds: {
      families: {
        test: {
          // The program resolves (the dispatch check passed); the enabler is revoked before `hello`.
          program: () => {
            revoked = true;
            return { binary: "fin-workers", args: ["test"] };
          },
          usable: () => (revoked ? HELD : undefined),
        },
      },
    },
  });
  const v = await t.runJob("test.echo", { value: 1 });
  expect(v).toMatchObject({ state: "failed", attempts: 1, error: { code: "STAGE_HELD", details: { reason: "needsPerson" } } });
  expect(v.result).toBeUndefined();
});

test("warm_refused_at_the_final_check_ends_early_and_frees_the_worker", { timeout: 60_000 }, async () => {
  let asked = 0;
  // The spawn's and the pool's checks pass (the first two asks); the enabler is revoked before
  // `start`: refused at the final check (the third) only.
  const t = await testEngine({ testKinds: { families: { test: { usable: () => (++asked === 3 ? HELD : undefined) } } } });
  const v = await t.runJob("test.warm", { value: 1 });
  expect(asked).toBe(3);
  expect(v).toMatchObject({ state: "failed", attempts: 1, error: { code: "STAGE_HELD" } });
  expect(v.result).toBeUndefined();
  // Its slot is free and the worker is the pool's: the next job runs on it.
  const [worker] = t.engine.workers().warm;
  expect(worker).toMatchObject({ state: "ready", served: 0 });
  const next = await t.runJob("test.warm", { value: 2 });
  expect(next).toMatchObject({ state: "succeeded" });
  expect(t.engine.workers().warm).toEqual([expect.objectContaining({ pid: worker!.pid, served: 1 })]);
});

test("warm_attempt_asks_the_spawn_the_pool_and_the_final_check", { timeout: 60_000 }, async () => {
  let asked = 0;
  // The final check is the last one: none inside the start path after it, where a refusal could
  // not end the attempt (the job would keep its slot and the worker stay busy). The first ask is
  // the new worker's, right before its spawn (8I review: `jobs-warm-spawn-refusal.test.ts`).
  const t = await testEngine({ testKinds: { families: { test: { usable: () => (++asked, undefined) } } } });
  expect(await t.runJob("test.warm", { value: 1 })).toMatchObject({ state: "succeeded" });
  expect(asked).toBe(3);
});

test("cold_held_at_dispatch_is_deterministic_not_a_spawn_retry", { timeout: 60_000 }, async () => {
  let asked = 0;
  const t = await testEngine({ testKinds: { families: { test: { usable: () => (++asked > 0 ? HELD : undefined) } } } });
  const v = await t.runJob("test.echo", { value: 1 }, { maxAttempts: 3 });
  expect(v).toMatchObject({ state: "failed", attempts: 1, error: { code: "STAGE_HELD" } });
});

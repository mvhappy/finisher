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

test("warm_revoked_after_the_worker_was_taken_starts_nothing", { timeout: 60_000 }, async () => {
  let asked = 0;
  // The pool's check passes (the first ask); the enabler is revoked before `start` (the next).
  const t = await testEngine({ testKinds: { families: { test: { usable: () => (++asked >= 2 ? HELD : undefined) } } } });
  const v = await t.runJob("test.warm", { value: 1 });
  expect(asked).toBeGreaterThanOrEqual(2);
  expect(v).toMatchObject({ state: "failed", attempts: 1, error: { code: "STAGE_HELD" } });
  expect(v.result).toBeUndefined();
});

test("cold_held_at_dispatch_is_deterministic_not_a_spawn_retry", { timeout: 60_000 }, async () => {
  let asked = 0;
  const t = await testEngine({ testKinds: { families: { test: { usable: () => (++asked > 0 ? HELD : undefined) } } } });
  const v = await t.runJob("test.echo", { value: 1 }, { maxAttempts: 3 });
  expect(v).toMatchObject({ state: "failed", attempts: 1, error: { code: "STAGE_HELD" } });
});

// A family's refusal that lands while a warm worker's start awaits its setup (8I review, late
// Codex): the pool resolved the program for its key's queued job (the family's `held` passed),
// then a `managed` forbid or a person's off stops the plugin's hook. The pool asks the family's
// `usable` again right before `host.spawn`: no process starts, and the job fails as it would have
// at the program's resolution.
import { afterEach, expect, test } from "vitest";
import { finError } from "../src/errors.ts";
import { FakeHost } from "./support/fake-host.ts";
import { closeTestEngines, testEngine } from "./support/jobs.ts";

afterEach(closeTestEngines);

const STOPPED = finError("PLUGIN_NOT_ENABLED_FOR_PROJECT", "stopped meanwhile", { plugin: "@acme/x", by: "managed" });

test("warm_refused_during_the_start_setup_spawns_nothing", { timeout: 60_000 }, async () => {
  let stopped = false;
  // Before the fix the worker came up (and was refused only at the job's dispatch).
  const fake = new FakeHost((h, proc) => {
    h.emit({ type: "hello", proc, hello: { v: 1, minor: 0, role: "worker", family: "test", kinds: [{ kind: "test.warm", version: 1 }], warm: true, pid: 1000 + proc } });
  });
  const t = await testEngine({
    jobHost: fake.factory,
    testKinds: {
      families: {
        test: {
          // The program resolves (the check at resolution passed); the stop lands during the setup.
          program: () => {
            stopped = true;
            return { binary: "fin-workers", args: ["test"] };
          },
          usable: () => (stopped ? STOPPED : undefined),
        },
      },
    },
  });
  const v = await t.runJob("test.warm", { value: 1 });
  expect(fake.spawns).toEqual([]);
  expect(v).toMatchObject({ state: "failed", error: { code: "PLUGIN_NOT_ENABLED_FOR_PROJECT" } });
  expect(t.engine.workers().warm).toEqual([]);
});

// The kind hooks (5C-1 plan Decision 40): `prepare` before any process, `onSucceeded` after the
// group is gone and before the directory is deleted, persisted first, at-least-once.
import { existsSync } from "node:fs";
import { join } from "node:path";
import { FinError } from "@finisher/contracts";
import { Deferred, Effect } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import type { JobEngine } from "../../src/jobs/engine.ts";
import { DEFAULT_HOOK_TIMEOUT_S, hookTimeoutOf } from "../../src/jobs/hooks.ts";
import type { JobRow } from "../../src/jobs/store.ts";
import { closeTestEngines, processGone, run, testEngine, until, testClock, waitThroughBackoff } from "../support/jobs.ts";

afterEach(closeTestEngines);

// A killed worker that is not reaped yet is a zombie, which `kill(pid, 0)` still finds: under
// load the reaping lags the group's exit, so "gone" counts a zombie as gone (`processGone`).
const alive = (pid: number): boolean => !processGone(pid);

describe("kind hooks", () => {
  test("prepare_writes_before_any_process", async () => {
    const holder: { engine?: JobEngine; processes?: number | undefined } = {};
    const clock = await testClock();
    const t = await testEngine({
      clock: clock.clock,
      testKinds: {
        overrides: {
          "test.files": {
            prepare: (ctx) =>
              Effect.promise(async () => {
                holder.processes = holder.engine?.workers().processes.length;
                const fh = await ctx.open("in/data.txt", "w");
                await fh.writeFile("mine\n");
                await fh.close();
                return { extra: { from: "prepare", attempt: ctx.attempt } };
              }),
          },
        },
      },
    });
    holder.engine = t.engine;
    const v = await waitThroughBackoff(t, clock, (await t.submit("test.files", { failOnAttempt: 1 })).id);
    expect(v.state).toBe("succeeded");
    expect(holder.processes).toBe(0);
    // Once per job directory: attempt 2 reused it, so `extra` is still attempt 1's.
    expect((t.jobs.row(v.id) as JobRow).extra).toEqual({ from: "prepare", attempt: 1 });
    expect((v.result as { files: Array<{ name: string; bytes: number }> }).files[0]).toMatchObject({ name: "in/data.txt", bytes: 5 });
  });

  test("prepare_each_attempt_runs_before_every_attempt", async () => {
    const clock = await testClock();
    const seen: number[] = [];
    const t = await testEngine({
      clock: clock.clock,
      testKinds: {
        overrides: {
          "test.files": {
            prepareEachAttempt: true,
            prepare: (ctx) =>
              Effect.promise(async () => {
                seen.push(ctx.attempt);
                const fh = await ctx.open("in/data.txt", "w");
                await fh.writeFile(`attempt ${ctx.attempt}\n`);
                await fh.close();
                return { extra: { attempt: ctx.attempt } };
              }),
          },
        },
      },
    });
    const v = await waitThroughBackoff(t, clock, (await t.submit("test.files", { failOnAttempt: 1 })).id);
    expect(v.state).toBe("succeeded");
    expect(seen).toEqual([1, 2]);
    expect((t.jobs.row(v.id) as JobRow).extra).toEqual({ attempt: 2 });
    // Rewritten, not appended: attempt 2's input is whole.
    expect((v.result as { files: Array<{ name: string; bytes: number }> }).files[0]).toMatchObject({ name: "in/data.txt", bytes: 10 });
  });

  test("prepare_failure_fails_the_job_without_a_process", async () => {
    const t = await testEngine({
      testKinds: { overrides: { "test.files": { prepare: () => Effect.fail(new FinError({ code: "PREP_BAD", message: "no", details: {} })) } } },
    });
    const v = await t.runJob("test.files", {});
    expect(v).toMatchObject({ state: "failed", attempts: 1, error: { code: "PREP_BAD" } });
    expect(t.sink.exits).toHaveLength(0);
  });

  test("on_succeeded_runs_after_group_exit_before_delete", async () => {
    const seen: { pidAlive?: boolean; exited?: boolean; dir?: boolean; dirPath?: string } = {};
    const t = await testEngine({
      testKinds: {
        overrides: {
          "test.echo": {
            onSucceeded: (ctx) =>
              Effect.sync(() => {
                seen.pidAlive = alive((ctx.result as { pid: number }).pid);
                // The worker's exit was reported before the hook ran: that order does not depend on timing.
                seen.exited = t.sink.exits.some((x) => x.role === "worker");
                seen.dirPath = join(t.serverData, "jobs", ctx.job.id);
                seen.dir = existsSync(seen.dirPath);
              }),
          },
        },
      },
    });
    const v = await t.runJob("test.echo", { value: 1, report: ["pid"] });
    expect(v.state).toBe("succeeded");
    expect(seen).toMatchObject({ pidAlive: false, exited: true, dir: true });
    await until(() => !existsSync(seen.dirPath!));
  });

  test("result_and_phase_persisted_before_the_hook", async () => {
    const holder: { row?: JobRow | undefined; read?: (id: string) => JobRow | undefined } = {};
    const t = await testEngine({
      testKinds: {
        overrides: { "test.echo": { onSucceeded: (ctx) => Effect.sync(() => void (holder.row = holder.read?.(ctx.job.id))) } },
      },
    });
    holder.read = (id) => t.jobs.row(id);
    const v = await t.runJob("test.echo", { value: "r" });
    expect(holder.row).toMatchObject({ state: "running", phase: "hooks", result: { value: "r" } });
    expect(v.state).toBe("succeeded");
  });

  test("on_succeeded_can_replace_the_result", async () => {
    const t = await testEngine({
      testKinds: {
        overrides: {
          "test.echo": {
            onSucceeded: (ctx) => Effect.succeed({ replaced: (ctx.result as { value: unknown }).value, rerun: ctx.rerun, items: ctx.items.size }),
          },
        },
      },
    });
    const v = await t.runJob("test.echo", { value: 7 });
    expect(v.result).toEqual({ replaced: 7, rerun: false, items: 0 });
  });

  test("on_succeeded_failure_fails_the_job", async () => {
    const t = await testEngine({
      testKinds: { overrides: { "test.echo": { onSucceeded: () => Effect.fail(new FinError({ code: "HOOK_BAD", message: "no", details: { why: 1 } })) } } },
    });
    const v = await t.runJob("test.echo", { value: 1 });
    expect(v).toMatchObject({ state: "failed", attempts: 1, error: { code: "HOOK_BAD", details: { why: 1 } } });
    expect(t.sink.done[0]).toMatchObject({ outcome: "failed", code: "HOOK_BAD" });
  });

  test("hook_timeout_is_job_timeout", async () => {
    const t = await testEngine({ testKinds: { overrides: { "test.echo": { hookTimeoutS: 0.2, onSucceeded: () => Effect.never } } } });
    const v = await t.runJob("test.echo", { value: 1 });
    expect(v).toMatchObject({ state: "failed", error: { code: "JOB_TIMEOUT", details: { hook: "onSucceeded" } } });
  });

  // 8L #938: `hookTimeoutS: Infinity` is no bound (a file import's commit, which no timer may
  // interrupt): far past the default on the engine's clock, the hook still runs, then ends it.
  test("unbounded_hook_never_times_out", async () => {
    const tc = await testClock();
    const gate = Effect.runSync(Deferred.make<void>());
    let entered = false;
    const t = await testEngine({
      clock: tc.clock,
      testKinds: { overrides: { "test.echo": { hookTimeoutS: Infinity, onSucceeded: () => Effect.sync(() => void (entered = true)).pipe(Effect.andThen(Deferred.await(gate))) } } },
    });
    const v = await t.submit("test.echo", { value: 1 });
    await until(() => entered);
    await tc.adjust(DEFAULT_HOOK_TIMEOUT_S * 1000 * 1000);
    expect((await run(t.engine.get(v.id))).state).toBe("running");
    Effect.runSync(Deferred.succeed(gate, undefined));
    expect(await t.wait(v.id)).toMatchObject({ state: "succeeded" });
    await tc.close();
  });

  // #938 round 5: bounds per hook. A file job's `prepare` (staging its input) stays bounded while
  // its `onSucceeded` (its commit) has none.
  test("per_hook_bounds_prepare_times_out_onsucceeded_does_not", async () => {
    const tc = await testClock();
    const gate = Effect.runSync(Deferred.make<void>());
    let preparing = false;
    let entered = false;
    const stalls = (params: unknown) => (params as { value?: { stall?: boolean } }).value?.stall === true;
    const t = await testEngine({
      clock: tc.clock,
      testKinds: {
        overrides: {
          "test.echo": {
            hookTimeoutS: { prepare: 1, onSucceeded: Infinity },
            prepare: (ctx) => (stalls(ctx.job.params) ? Effect.sync(() => void (preparing = true)).pipe(Effect.andThen(Effect.never)) : Effect.void),
            onSucceeded: () => Effect.sync(() => void (entered = true)).pipe(Effect.andThen(Deferred.await(gate))),
          },
        },
      },
    });
    const stuck = await t.submit("test.echo", { value: { stall: true } });
    await until(() => preparing);
    await tc.adjust(1000);
    await until(() => t.jobs.get(stuck.id)?.finishedAt !== undefined);
    expect(t.jobs.get(stuck.id)).toMatchObject({ state: "failed", error: { code: "JOB_TIMEOUT", details: { hook: "prepare" } } });
    const v = await t.submit("test.echo", { value: 2 });
    await until(() => entered);
    await tc.adjust(DEFAULT_HOOK_TIMEOUT_S * 1000 * 1000);
    expect((await run(t.engine.get(v.id))).state).toBe("running");
    Effect.runSync(Deferred.succeed(gate, undefined));
    expect(await t.wait(v.id)).toMatchObject({ state: "succeeded" });
    await tc.close();
  });

  // #938 round 6: an object bound routes each hook: `resourceHealthy` takes `prepare`'s.
  test("object_bounds_route_each_hook", () => {
    const kind = { hookTimeoutS: { prepare: 3, onSucceeded: 9 } };
    expect(hookTimeoutOf(kind, {}, "prepare")).toBe(3);
    expect(hookTimeoutOf(kind, {}, "resourceHealthy")).toBe(3);
    expect(hookTimeoutOf(kind, {}, "onSucceeded")).toBe(9);
    expect(hookTimeoutOf({ hookTimeoutS: () => ({ prepare: 4, onSucceeded: Infinity }) }, {}, "onSucceeded")).toBe(Infinity);
  });

  test("cancel_during_hook_ends_succeeded", async () => {
    const gate = Effect.runSync(Deferred.make<void>());
    let entered = false;
    const t = await testEngine({
      testKinds: {
        overrides: {
          "test.echo": {
            onSucceeded: () =>
              Effect.sync(() => {
                entered = true;
              }).pipe(Effect.andThen(Deferred.await(gate))),
          },
        },
      },
    });
    const v = await t.submit("test.echo", { value: 1 });
    await until(() => entered);
    const during = await run(t.engine.cancel(v.id));
    expect(during.state).toBe("running");
    Effect.runSync(Deferred.succeed(gate, undefined));
    const end = await t.wait(v.id);
    expect(end.state).toBe("succeeded");
    expect(t.sink.done).toHaveLength(1);
  });
});

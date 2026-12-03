// The kind hooks (5C-1 plan Decision 40): `prepare` before any process, `onSucceeded` after the
// group is gone and before the directory is deleted, persisted first, at-least-once.
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { FinError } from "@finisher/contracts";
import { Deferred, Effect } from "effect";
import { afterEach, describe, expect, test, vi } from "vitest";
import type { Engine, JobEngine } from "../../src/jobs/engine.ts";
import { openControlStore } from "../../src/control/db.ts";
import { DEFAULT_HOOK_TIMEOUT_S, HOOK_END_REMIND_EVERY, HOOK_END_RETRY_MS, hookTimeoutOf } from "../../src/jobs/hooks.ts";
import { JobStore, type JobRow } from "../../src/jobs/store.ts";
import { FakeHost } from "../support/fake-host.ts";
import { closeTestEngines, processGone, run, testEngine, until, testClock, type TestClockHandle, waitThroughBackoff } from "../support/jobs.ts";

const scratch: string[] = [];
afterEach(async () => {
  await closeTestEngines();
  vi.restoreAllMocks();
  for (const d of scratch.splice(0)) rmSync(d, { recursive: true, force: true });
});

function serverData(): string {
  const d = mkdtempSync(join(tmpdir(), "fin-hooks-"));
  scratch.push(d);
  return d;
}

async function advanceUntilIdle(engine: JobEngine, clock: TestClockHandle): Promise<void> {
  for (let i = 0; i < 30 && (engine as Engine).active.size > 0; i++) {
    await clock.adjust(50);
  }
}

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

describe("terminal-write failure after onSucceeded (#1055)", () => {
  test("transient_terminal_write_failure_retries_and_succeeds", async () => {
    const clock = await testClock();
    try {
      let hookCalls = 0;
      let succeededWrites = 0;
      const t = await testEngine({
        clock: clock.clock,
        testKinds: {
          overrides: {
            "test.echo": {
              onSucceeded: (ctx) =>
                Effect.sync(() => {
                  hookCalls++;
                  return { committed: true, value: (ctx.result as { value: unknown }).value };
                }),
            },
          },
        },
      });
      const real = JobStore.prototype.transition;
      vi.spyOn(JobStore.prototype, "transition").mockImplementation(function (this: JobStore, id, to, patch) {
        if (to === "succeeded" && ++succeededWrites === 1) throw new Error("SQLITE_BUSY: database is locked");
        return real.call(this, id, to, patch);
      });
      const v = await t.submit("test.echo", { value: 42 });
      await until(() => hookCalls === 1 && succeededWrites >= 1);
      await advanceUntilIdle(t.engine, clock);
      const done = await t.wait(v.id);
      expect(done).toMatchObject({ state: "succeeded", result: { committed: true, value: 42 } });
      expect(done.error).toBeUndefined();
      // Only the terminal write was retried; the hook itself did not run twice.
      expect(hookCalls).toBe(1);
      expect(succeededWrites).toBe(2);
      expect(t.sink.done).toHaveLength(1);
      expect(t.sink.done[0]).toMatchObject({ outcome: "succeeded", attempts: 1 });
      expect(t.sink.done[0]?.runMicros).toBeGreaterThan(0);
      await until(() => !existsSync(join(t.serverData, "jobs", v.id)));
      await t.close();
    } finally {
      await clock.close();
    }
  });

  test("long_terminal_write_outage_retries_until_it_lands_without_rerunning_the_hook", async () => {
    const clock = await testClock();
    try {
      let hookCalls = 0;
      let succeededWrites = 0;
      // Past the backoff and one reminder period: the write keeps being tried at its last step's pace.
      const failures = HOOK_END_RETRY_MS.length + HOOK_END_REMIND_EVERY + 1;
      const at: number[] = [];
      const t = await testEngine({
        clock: clock.clock,
        testKinds: {
          overrides: {
            "test.echo": {
              onSucceeded: (ctx) =>
                Effect.sync(() => {
                  hookCalls++;
                  return { committed: true, value: (ctx.result as { value: unknown }).value };
                }),
            },
          },
        },
      });
      const warnings: string[] = [];
      const engine = t.engine as Engine;
      const log = engine.env.log;
      vi.spyOn(engine.env, "log").mockImplementation((level, message) => {
        if (level === "warning" && message.includes("terminal write")) warnings.push(message);
        log(level, message);
      });
      const real = JobStore.prototype.transition;
      vi.spyOn(JobStore.prototype, "transition").mockImplementation(function (this: JobStore, id, to, patch) {
        if (to === "succeeded") at.push(clock.now());
        if (to === "succeeded" && ++succeededWrites <= failures) throw new Error("SQLITE_FULL: database or disk is full");
        return real.call(this, id, to, patch);
      });
      const v = await t.submit("test.echo", { value: 5 });
      await until(() => hookCalls === 1 && succeededWrites === 1);
      // The clock moves only here, by each retry's expected delay: every attempt lands exactly then.
      for (let i = 0; i < failures; i++) {
        const delay = HOOK_END_RETRY_MS[Math.min(i, HOOK_END_RETRY_MS.length - 1)]!;
        await clock.adjust(delay);
        await until(() => succeededWrites === i + 2);
        expect(at[i + 1]! - at[i]!).toBe(delay);
      }
      const done = await t.wait(v.id);
      expect(done).toMatchObject({ state: "succeeded", result: { committed: true, value: 5 } });
      expect(succeededWrites).toBe(failures + 1);
      expect(hookCalls).toBe(1);
      expect(t.sink.done).toEqual([expect.objectContaining({ outcome: "succeeded" })]);
      // Each backoff step is logged, then a reminder every HOOK_END_REMIND_EVERY retries: no warning per retry.
      expect(warnings).toHaveLength(HOOK_END_RETRY_MS.length + 2);
      expect(warnings.at(-2)).toMatch(`still failing after ${HOOK_END_RETRY_MS.length + 1} attempts`);
      expect(warnings.at(-1)).toMatch(`still failing after ${HOOK_END_RETRY_MS.length + HOOK_END_REMIND_EVERY + 1} attempts`);
      await t.close();
    } finally {
      await clock.close();
    }
  });

  test("terminal_write_failing_at_close_stays_in_hooks_and_reruns_at_the_next_start", async () => {
    const data = serverData();
    const clock = await testClock();
    try {
      const calls: Array<{ rerun: boolean }> = [];
      let succeededWrites = 0;
      const opts = {
        serverData: data,
        testKinds: {
          overrides: {
            "test.echo": {
              onSucceeded: (ctx: { rerun: boolean; result: unknown }) =>
                Effect.sync(() => {
                  calls.push({ rerun: ctx.rerun });
                  return { committed: true, value: (ctx.result as { value: unknown }).value };
                }),
            },
          },
        },
      };
      const first = await testEngine({ ...opts, clock: clock.clock });
      const real = JobStore.prototype.transition;
      const spy = vi.spyOn(JobStore.prototype, "transition").mockImplementation(function (this: JobStore, id, to, patch) {
        if (to === "succeeded") {
          succeededWrites++;
          throw new Error("SQLITE_FULL: database or disk is full");
        }
        return real.call(this, id, to, patch);
      });
      const v = await first.submit("test.echo", { value: 99 });
      await until(() => calls.length === 1 && succeededWrites >= 1);
      for (let i = 0; i < 20 && succeededWrites <= HOOK_END_RETRY_MS.length + 1; i++) await clock.adjust(250);
      // Still retrying: never failed/INTERNAL, the row in phase: hooks, the run alive.
      const before = succeededWrites;
      expect(before).toBeGreaterThan(HOOK_END_RETRY_MS.length + 1);
      expect(first.jobs.row(v.id)).toMatchObject({ state: "running", phase: "hooks" });
      expect((first.engine as Engine).active.size).toBe(1);
      // A close cuts the sleep short without moving the clock: one last write, then it gives up.
      await first.close();
      expect(succeededWrites).toBe(before + 1);
      expect(first.sink.done).toEqual([]);
      expect(existsSync(join(data, "jobs", v.id))).toBe(true);
      spy.mockRestore();
      // The closed store is finalized: a fresh one reads the row the close left.
      const control = openControlStore(data, { serverId: "sid-test", checkpoint: false });
      try {
        const left = new JobStore(control).row(v.id);
        expect(left).toMatchObject({ state: "running", phase: "hooks" });
        expect(left?.finishedAt).toBeUndefined();
      } finally {
        await control.close();
      }
      // The next start re-runs onSucceeded (rerun: true), as after a stop during the hook.
      const second = await testEngine(opts);
      const done = await second.wait(v.id);
      expect(done).toMatchObject({ state: "succeeded", result: { committed: true, value: 99 } });
      expect(calls).toEqual([{ rerun: false }, { rerun: true }]);
      expect(second.sink.done).toEqual([expect.objectContaining({ outcome: "succeeded" })]);
      await until(() => !existsSync(join(data, "jobs", v.id)));
      await second.close();
    } finally {
      await clock.close();
    }
  });

  test("failed_hook_terminal_write_failure_retries_and_keeps_hook_error", async () => {
    const clock = await testClock();
    try {
      let hookFailWrites = 0;
      const t = await testEngine({
        clock: clock.clock,
        testKinds: {
          overrides: {
            "test.echo": {
              onSucceeded: () => Effect.fail(new FinError({ code: "HOOK_BAD", message: "hook refused", details: { why: 7 } })),
            },
          },
        },
      });
      const real = JobStore.prototype.transition;
      vi.spyOn(JobStore.prototype, "transition").mockImplementation(function (this: JobStore, id, to, patch) {
        if (to === "failed" && patch?.error?.code === "HOOK_BAD" && ++hookFailWrites === 1) {
          throw new Error("SQLITE_BUSY: database is locked");
        }
        return real.call(this, id, to, patch);
      });
      const v = await t.submit("test.echo", { value: 1 });
      await until(() => hookFailWrites >= 1);
      await advanceUntilIdle(t.engine, clock);
      const done = await t.wait(v.id);
      expect(done).toMatchObject({ state: "failed", error: { code: "HOOK_BAD", details: { why: 7 } } });
      expect(hookFailWrites).toBe(2);
      expect(t.sink.done).toEqual([expect.objectContaining({ outcome: "failed", code: "HOOK_BAD" })]);
      await t.close();
    } finally {
      await clock.close();
    }
  });

  test("a_throw_before_the_hook_still_ends_the_job_failed_internal", async () => {
    const clock = await testClock();
    try {
      let hookCalls = 0;
      const t = await testEngine({
        clock: clock.clock,
        testKinds: { overrides: { "test.echo": { onSucceeded: () => Effect.sync(() => void hookCalls++) } } },
      });
      // The hook context's items read throws: the hook never ran, so the runner's INTERNAL failure stands.
      vi.spyOn(JobStore.prototype, "items").mockImplementationOnce(() => {
        throw new Error("SQLITE_BUSY: database is locked");
      });
      const v = await t.submit("test.echo", { value: 1 });
      const done = await t.wait(v.id);
      expect(done).toMatchObject({ state: "failed", error: { code: "INTERNAL" } });
      expect(hookCalls).toBe(0);
      expect((t.engine as Engine).unfinished).toBe(0);
      await t.close();
    } finally {
      await clock.close();
    }
  });

  test("crash_during_terminal_write_retry_stops_without_writing_and_recovers_on_restart", async () => {
    const data = serverData();
    const clock = await testClock();
    try {
      let hookCalls = 0;
      let succeededWrites = 0;
      const opts = {
        serverData: data,
        testKinds: {
          overrides: {
            "test.echo": {
              onSucceeded: (ctx: { result: unknown }) =>
                Effect.sync(() => {
                  hookCalls++;
                  return { committed: true, value: (ctx.result as { value: unknown }).value };
                }),
            },
          },
        },
      };
      const first = await testEngine({ ...opts, clock: clock.clock });
      const real = JobStore.prototype.transition;
      const spy = vi.spyOn(JobStore.prototype, "transition").mockImplementation(function (this: JobStore, id, to, patch) {
        if (to === "succeeded") {
          succeededWrites++;
          throw new Error("SQLITE_BUSY: database is locked");
        }
        return real.call(this, id, to, patch);
      });
      const v = await first.submit("test.echo", { value: 7 });
      await until(() => hookCalls === 1 && succeededWrites === 1);
      // Engine crashes while sleeping before retry 1: nothing more is written.
      await first.crash();
      spy.mockRestore();
      expect(succeededWrites).toBe(1);
      expect(first.sink.done).toEqual([]);
      const second = await testEngine(opts);
      const done = await second.wait(v.id);
      expect(done).toMatchObject({ state: "succeeded", result: { committed: true, value: 7 } });
      expect(hookCalls).toBe(2);
      await second.close();
    } finally {
      await clock.close();
    }
  });

  test("post_commit_throw_in_announce_does_not_retry_or_claim_phase_hooks", async () => {
    const clock = await testClock();
    try {
      let startedA: { proc: number; job: string } | undefined;
      const fake = new FakeHost((host, proc) => {
        host.emit({
          type: "hello",
          proc,
          hello: { v: 1, minor: 0, role: "worker", family: "test", kinds: [{ kind: "test.echo", version: 1 }], warm: false, pid: 1 },
        });
      });
      fake.onSend = (_host, proc, msg) => {
        if (msg.t === "start" && startedA === undefined) startedA = { proc, job: msg.job.id };
      };
      const t = await testEngine({
        clock: clock.clock,
        cores: 2,
        jobHost: fake.factory,
        testKinds: {
          overrides: {
            "test.echo": {
              onSucceeded: (ctx) => Effect.succeed({ committed: true, value: (ctx.result as { value: unknown }).value }),
            },
          },
        },
      });
      const engine = t.engine as Engine;
      const logs: Array<{ level: string; message: string }> = [];
      const origDLog = engine.d.log;
      const origEnvLog = engine.env.log;
      const recordLog = (orig: Engine["d"]["log"]) => (level: "debug" | "warning" | "error", message: string) => {
        logs.push({ level, message });
        orig(level, message);
      };
      vi.spyOn(engine.d, "log").mockImplementation(recordLog(origDLog));
      vi.spyOn(engine.env, "log").mockImplementation(recordLog(origEnvLog));

      const a = await t.submit("test.echo", { value: 1 });
      await until(() => startedA !== undefined);

      let aSucceededWrites = 0;
      let illegalTransitions = 0;
      const real = JobStore.prototype.transition;
      vi.spyOn(JobStore.prototype, "transition").mockImplementation(function (this: JobStore, id, to, patch) {
        if (id === a.id && to === "succeeded") aSucceededWrites++;
        try {
          return real.call(this, id, to, patch);
        } catch (e) {
          if (/illegal job transition/i.test(String(e))) illegalTransitions++;
          throw e;
        }
      });
      const origAnnounce = engine.announce;
      vi.spyOn(engine, "announce").mockImplementationOnce(function (this: Engine, view, stats) {
        origAnnounce.call(this, view, stats);
        throw new Error("SQLITE_BUSY: post-commit failure");
      });

      const clockBefore = clock.now();
      const s = startedA!;
      fake.emit({ type: "message", proc: s.proc, msg: { t: "result", job: s.job, value: { value: 1 } } });
      fake.exit(s.proc, { reason: "exited", code: 0 });
      // Wait for cleanup without advancing the clock (Finding 4: no race with async dir removal).
      await until(() => engine.active.size === 0 || logs.some((l) => /retrying in/i.test(l.message)));

      expect(engine.active.size).toBe(0);
      expect(aSucceededWrites).toBe(1);
      expect(illegalTransitions).toBe(0);
      expect(clock.now()).toBe(clockBefore);
      expect(t.jobs.get(a.id)).toMatchObject({ state: "succeeded", result: { committed: true, value: 1 } });
      expect(t.jobs.row(a.id)?.phase).toBe("done");
      expect(t.sink.done).toEqual([expect.objectContaining({ outcome: "succeeded" })]);
      expect(logs.some((l) => l.level === "error" && l.message.includes("SQLITE_BUSY"))).toBe(true);
      expect(logs.some((l) => /phase:\s*hooks|restart recovery|illegal job transition/i.test(l.message))).toBe(false);
      await t.close();
    } finally {
      await clock.close();
    }
  });

  test("retrying_terminal_write_frees_the_slot_for_a_queued_cold_job", async () => {
    const clock = await testClock();
    try {
      const started = new Map<string, number>();
      const fake = new FakeHost((host, proc) => {
        host.emit({
          type: "hello",
          proc,
          hello: { v: 1, minor: 0, role: "worker", family: "test", kinds: [{ kind: "test.echo", version: 1 }], warm: false, pid: 1 },
        });
      });
      fake.onSend = (_host, proc, msg) => {
        if (msg.t === "start") started.set(msg.job.id, proc);
      };
      const t = await testEngine({
        clock: clock.clock,
        cores: 2,
        jobHost: fake.factory,
        testKinds: {
          overrides: {
            "test.echo": {
              onSucceeded: (ctx) => Effect.succeed({ committed: true, value: (ctx.result as { value: unknown }).value }),
            },
          },
        },
      });
      const engine = t.engine as Engine;
      const a = await t.submit("test.echo", { value: 1 });
      await until(() => started.has(a.id));
      const b = await t.submit("test.echo", { value: 2 });
      expect(t.jobs.get(b.id)?.state).toBe("queued");

      let aSucceededWrites = 0;
      let storeDown = true;
      const real = JobStore.prototype.transition;
      vi.spyOn(JobStore.prototype, "transition").mockImplementation(function (this: JobStore, id, to, patch) {
        if (id === a.id && to === "succeeded") {
          aSucceededWrites++;
          if (storeDown) throw new Error("SQLITE_FULL: database or disk is full");
        }
        return real.call(this, id, to, patch);
      });

      const procA = started.get(a.id)!;
      fake.emit({ type: "message", proc: procA, msg: { t: "result", job: a.id, value: { value: 1 } } });
      fake.exit(procA, { reason: "exited", code: 0 });
      // The clock stands still: A sleeps before its first retry while B takes the freed cpu slot.
      await until(() => aSucceededWrites === 1 && started.has(b.id));
      expect(t.jobs.row(a.id)).toMatchObject({ state: "running", phase: "hooks" });
      expect(engine.runs.has(a.id)).toBe(true);
      const procB = started.get(b.id)!;
      fake.emit({ type: "message", proc: procB, msg: { t: "result", job: b.id, value: { value: 2 } } });
      fake.exit(procB, { reason: "exited", code: 0 });
      expect(await t.wait(b.id)).toMatchObject({ state: "succeeded", result: { committed: true, value: 2 } });
      // The store recovers: A's next retry lands, its hook not run again.
      storeDown = false;
      await clock.adjust(HOOK_END_RETRY_MS[0]!);
      expect(await t.wait(a.id)).toMatchObject({ state: "succeeded", result: { committed: true, value: 1 } });
      expect(aSucceededWrites).toBe(2);
      await t.close();
    } finally {
      await clock.close();
    }
  });

  test("a_throwing_dispatch_in_the_retry_pump_never_reaches_the_retrying_job", async () => {
    const clock = await testClock();
    try {
      const started = new Map<string, number>();
      const fake = new FakeHost((host, proc) => {
        host.emit({
          type: "hello",
          proc,
          hello: { v: 1, minor: 0, role: "worker", family: "test", kinds: [{ kind: "test.echo", version: 1 }], warm: false, pid: 1 },
        });
      });
      fake.onSend = (_host, proc, msg) => {
        if (msg.t === "start") started.set(msg.job.id, proc);
      };
      let hookCalls = 0;
      const t = await testEngine({
        clock: clock.clock,
        cores: 2,
        jobHost: fake.factory,
        testKinds: { overrides: { "test.echo": { onSucceeded: () => Effect.sync(() => void hookCalls++) } } },
      });
      const engine = t.engine as Engine;
      const errors: string[] = [];
      const log = engine.env.log;
      vi.spyOn(engine.env, "log").mockImplementation((level, message) => {
        if (level === "error") errors.push(message);
        log(level, message);
      });
      const a = await t.submit("test.echo", { value: 1 });
      await until(() => started.has(a.id));
      const b = await t.submit("test.echo", { value: 2 });
      expect(t.jobs.get(b.id)?.state).toBe("queued");

      let aSucceededWrites = 0;
      let bRunningWrites = 0;
      let storeDown = true;
      const real = JobStore.prototype.transition;
      vi.spyOn(JobStore.prototype, "transition").mockImplementation(function (this: JobStore, id, to, patch) {
        if (id === a.id && to === "succeeded" && (aSucceededWrites++, storeDown)) throw new Error("SQLITE_FULL: database or disk is full");
        // B's start fails in the pump A's first failed write runs (B's lost dispatch is pre-existing).
        if (id === b.id && to === "running") {
          bRunningWrites++;
          throw new Error("SQLITE_BUSY: database is locked");
        }
        return real.call(this, id, to, patch);
      });

      const procA = started.get(a.id)!;
      fake.emit({ type: "message", proc: procA, msg: { t: "result", job: a.id, value: { value: 1 } } });
      fake.exit(procA, { reason: "exited", code: 0 });
      await until(() => aSucceededWrites === 1 && bRunningWrites === 1);
      expect(errors.some((m) => m.includes(`job ${a.id}: the queue's pump failed`))).toBe(true);
      // A is still retrying, never failed INTERNAL; once the store recovers its write lands.
      expect(t.jobs.row(a.id)).toMatchObject({ state: "running", phase: "hooks" });
      storeDown = false;
      await clock.adjust(HOOK_END_RETRY_MS[0]!);
      expect(await t.wait(a.id)).toMatchObject({ state: "succeeded" });
      expect(aSucceededWrites).toBe(2);
      expect(hookCalls).toBe(1);
      await t.close();
    } finally {
      await clock.close();
    }
  });

  test("close_completes_with_a_persistent_row_read_fault_while_a_terminal_write_retries", async () => {
    const data = serverData();
    const clock = await testClock();
    try {
      let succeededWrites = 0;
      const t = await testEngine({ serverData: data, clock: clock.clock, testKinds: { overrides: { "test.echo": { onSucceeded: () => Effect.succeed({ committed: true }) } } } });
      const realTransition = JobStore.prototype.transition;
      vi.spyOn(JobStore.prototype, "transition").mockImplementation(function (this: JobStore, id, to, patch) {
        if (to === "succeeded") {
          succeededWrites++;
          throw new Error("SQLITE_FULL: database or disk is full");
        }
        return realTransition.call(this, id, to, patch);
      });
      const v = await t.submit("test.echo", { value: 3 });
      await until(() => succeededWrites === 1);
      // The job sleeps before its next retry; now every read of its row fails too.
      const realRow = JobStore.prototype.row;
      vi.spyOn(JobStore.prototype, "row").mockImplementation(function (this: JobStore, id) {
        if (id === v.id) throw new Error("SQLITE_IOERR: disk I/O error");
        return realRow.call(this, id);
      });
      await expect(t.close()).resolves.toBeUndefined();
      vi.restoreAllMocks();
      const control = openControlStore(data, { serverId: "sid-test", checkpoint: false });
      try {
        expect(new JobStore(control).row(v.id)).toMatchObject({ state: "running", phase: "hooks" });
      } finally {
        await control.close();
      }
    } finally {
      await clock.close();
    }
  });

  test("committed_write_with_failed_readback_reconciles_admission_counters", async () => {
    const clock = await testClock();
    try {
      const started = new Map<string, number>();
      const fake = new FakeHost((host, proc) => {
        host.emit({
          type: "hello",
          proc,
          hello: { v: 1, minor: 0, role: "worker", family: "test", kinds: [{ kind: "test.echo", version: 1 }], warm: false, pid: 1 },
        });
      });
      fake.onSend = (_host, proc, msg) => {
        if (msg.t === "start") started.set(msg.job.id, proc);
      };
      const t = await testEngine({
        clock: clock.clock,
        cores: 2,
        queueLimit: 1,
        ownerLimit: 1,
        jobHost: fake.factory,
        testKinds: {
          overrides: {
            "test.echo": {
              onSucceeded: (ctx) => Effect.succeed({ committed: true, value: (ctx.result as { value: unknown }).value }),
            },
          },
        },
      });
      const engine = t.engine as Engine;
      const limitedOwner = { kind: "agent", id: "session-1" } as const;
      const a = await run(t.engine.submit(limitedOwner, { kind: "test.echo", params: { value: 1 } }));
      await until(() => started.has(a.id));

      let aSucceededWrites = 0;
      let readbackThrows = 0;
      const realTransition = JobStore.prototype.transition;
      vi.spyOn(JobStore.prototype, "transition").mockImplementation(function (this: JobStore, id, to, patch) {
        if (id === a.id && to === "succeeded") aSucceededWrites++;
        return realTransition.call(this, id, to, patch);
      });
      const realGet = JobStore.prototype.get;
      vi.spyOn(JobStore.prototype, "get").mockImplementation(function (this: JobStore, id) {
        // Throw once strictly AFTER the SQLite UPDATE in store.transition committed.
        if (id === a.id && readbackThrows === 0 && this.row(id)?.finishedAt !== undefined) {
          readbackThrows++;
          throw new Error("SQLITE_BUSY: readback failed");
        }
        return realGet.call(this, id);
      });

      const procA = started.get(a.id)!;
      fake.emit({ type: "message", proc: procA, msg: { t: "result", job: a.id, value: { value: 1 } } });
      fake.exit(procA, { reason: "exited", code: 0 });
      await until(() => engine.active.size === 0);

      expect(readbackThrows).toBe(1);
      expect(aSucceededWrites).toBe(1);
      expect(t.jobs.get(a.id)).toMatchObject({ state: "succeeded", result: { committed: true, value: 1 } });
      expect(t.jobs.row(a.id)?.phase).toBe("done");
      expect(engine.unfinished).toBe(0);
      expect(engine.owned.size).toBe(0);

      // Admission capacity (both global queueLimit: 1 and ownerLimit: 1) was freed.
      const b = await run(t.engine.submit(limitedOwner, { kind: "test.echo", params: { value: 2 } }));
      await until(() => started.has(b.id));
      const procB = started.get(b.id)!;
      fake.emit({ type: "message", proc: procB, msg: { t: "result", job: b.id, value: { value: 2 } } });
      fake.exit(procB, { reason: "exited", code: 0 });
      expect(await t.wait(b.id)).toMatchObject({ state: "succeeded", result: { committed: true, value: 2 } });
      await t.close();
    } finally {
      await clock.close();
    }
  });
});

// The engine's control state across a restart (readiness audit CTRL-J6): `pause {all}` and the
// hold of a job whose last attempt left an abandoned process persist; a queued row of a kind nobody
// registered fails `JOB_KIND_UNKNOWN` after `UNKNOWN_KIND_GRACE_MS` from the start, while one
// whose kind registered late in that window runs.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Hello, HostMsg, JobSpawnRequest } from "@finisher/core-types";
import { afterEach, describe, expect, test, vi } from "vitest";
import { openControlStore } from "../../src/control/db.ts";
import { ABANDONED_HOLD_MS, Engine } from "../../src/jobs/engine.ts";
import { EngineStateStore } from "../../src/jobs/engine-state.ts";
import { UNKNOWN_KIND_GRACE_MS } from "../../src/jobs/restart.ts";
import { JobStore } from "../../src/jobs/store.ts";
import { FakeHost } from "../support/fake-host.ts";
import { closeTestEngines, OWNER, run, testClock, testEngine, until } from "../support/jobs.ts";

const scratch: string[] = [];
afterEach(async () => {
  await closeTestEngines();
  vi.restoreAllMocks();
  for (const d of scratch.splice(0)) rmSync(d, { recursive: true, force: true });
});
function serverData(): string {
  const d = mkdtempSync(join(tmpdir(), "fin-persisted-"));
  scratch.push(d);
  return d;
}

const settle = (ms = 300): Promise<void> => new Promise((r) => setTimeout(r, ms));
const hello = (kind: string): Hello => ({ v: 1, minor: 0, role: "worker", family: "test", kinds: [{ kind, version: 1 }], warm: false, pid: 1 });
const jobOf = (msg: HostMsg): string => (msg.t === "start" ? msg.job.id : "");

/** A worker that says hello; `onStart(n)` answers its `n`th start. */
function scripted(kind: string, onStart: (host: FakeHost, proc: number, msg: HostMsg, n: number) => void): FakeHost {
  let n = 0;
  const fake = new FakeHost((host, proc) => host.emit({ type: "hello", proc, hello: hello(kind) }));
  fake.onSend = (host, proc, msg) => {
    if (msg.t === "start") onStart(host, proc, msg, ++n);
  };
  return fake;
}
const succeeds = (host: FakeHost, proc: number, msg: HostMsg): void => {
  host.emit({ type: "message", proc, msg: { t: "result", job: jobOf(msg), value: { ok: true } } });
  host.exit(proc, { reason: "exited", code: 0 });
};
/** The first attempt answers `retry: fresh` and is abandoned; later ones succeed. */
const abandonedThenOk = (kind: string): FakeHost =>
  scripted(kind, (host, proc, msg, n) => {
    if (n > 1) return succeeds(host, proc, msg);
    host.emit({ type: "message", proc, msg: { t: "error", job: jobOf(msg), error: { code: "GPU_DEVICE_LOST", message: "lost", retry: "fresh" } } });
    host.exit(proc, { reason: "abandoned" });
  });

describe("CTRL-J6: persisted pause {all} and holds", () => {
  test("pause_all_survives_a_restart", async () => {
    const data = serverData();
    const first = await testEngine({ serverData: data, jobHost: scripted("test.echo", succeeds).factory });
    await run(first.engine.pause({ all: true }));
    const v = await first.submit("test.echo", { value: 1 });
    await first.close();
    const fake = scripted("test.echo", succeeds);
    const second = await testEngine({ serverData: data, jobHost: fake.factory });
    await settle();
    expect(second.jobs.get(v.id)?.state).toBe("queued");
    expect(fake.spawns).toHaveLength(0);
    await run(second.engine.resume({ all: true }));
    expect(await second.wait(v.id)).toMatchObject({ state: "succeeded" });
    expect(new EngineStateStore(second.control).pausedAll()).toBe(false);
  });

  test("a_held_job_stays_held_after_a_restart", async () => {
    const data = serverData();
    const clock = await testClock();
    const first = await testEngine({ serverData: data, clock: clock.clock, jobHost: abandonedThenOk("test.echo").factory });
    const v = await first.submit("test.echo", { value: 1 });
    await until(() => first.jobs.get(v.id)?.state === "queued");
    await first.close();
    const fake = scripted("test.echo", succeeds);
    const second = await testEngine({ serverData: data, clock: clock.clock, jobHost: fake.factory });
    await settle();
    expect(fake.spawns).toHaveLength(0); // never run beside the process the last start abandoned
    expect(second.jobs.get(v.id)?.state).toBe("queued");
    await clock.adjust(ABANDONED_HOLD_MS);
    expect(await second.wait(v.id)).toMatchObject({ state: "failed", error: { code: "RESOURCE_STUCK", details: { reason: "abandoned" } } });
    expect(fake.spawns).toHaveLength(0);
    expect(new EngineStateStore(second.control).holds().size).toBe(0);
    await second.close();
    await clock.close();
  });

  test("a_released_hold_is_forgotten", async () => {
    const fake = abandonedThenOk("test.echo");
    const t = await testEngine({ jobHost: fake.factory });
    const v = await t.submit("test.echo", { value: 1 });
    await until(() => t.jobs.get(v.id)?.state === "queued");
    expect([...new EngineStateStore(t.control).holds().keys()]).toEqual([v.id]);
    fake.emit({ type: "abandonedExit", proc: 1 });
    expect(await t.wait(v.id)).toMatchObject({ state: "succeeded", attempts: 2 });
    expect(new EngineStateStore(t.control).holds().size).toBe(0);
  });
});

/** A job held by an abandoned process of its first attempt, across a restart on `clock`: the second engine and its host. */
async function heldAcrossRestart(clock: Awaited<ReturnType<typeof testClock>>) {
  const data = serverData();
  const first = await testEngine({ serverData: data, clock: clock.clock, jobHost: abandonedThenOk("test.echo").factory });
  const v = await first.submit("test.echo", { value: 1 });
  await until(() => first.jobs.get(v.id)?.state === "queued");
  await first.close();
  const fake = scripted("test.echo", succeeds);
  const second = await testEngine({ serverData: data, clock: clock.clock, jobHost: fake.factory });
  return { v, fake, second };
}
const stuck = { state: "failed", error: { code: "RESOURCE_STUCK", details: { reason: "abandoned" } } };

describe("Batch S review: a hold lasts through pause, resume, expiry and close", () => {
  test("a_restored_hold_survives_pause_and_resume", async () => {
    const clock = await testClock();
    const { v, fake, second } = await heldAcrossRestart(clock);
    await run(second.engine.pause({ job: v.id }));
    await run(second.engine.resume({ job: v.id }));
    await settle();
    expect(fake.spawns).toHaveLength(0);
    expect(second.jobs.get(v.id)?.state).toBe("queued");
    expect([...new EngineStateStore(second.control).holds().keys()]).toEqual([v.id]);
    await clock.adjust(ABANDONED_HOLD_MS);
    await until(() => second.jobs.get(v.id)?.state === "failed", 5000);
    expect(second.jobs.get(v.id)).toMatchObject(stuck);
    expect(fake.spawns).toHaveLength(0);
    await second.close();
    await clock.close();
  });

  test("a_live_hold_keeps_its_deadline_through_pause_and_resume", async () => {
    const clock = await testClock();
    const t = await testEngine({ clock: clock.clock, jobHost: abandonedThenOk("test.echo").factory });
    const v = await t.submit("test.echo", { value: 1 });
    await until(() => t.jobs.get(v.id)?.state === "queued");
    await clock.adjust(ABANDONED_HOLD_MS / 2);
    await run(t.engine.pause({ job: v.id }));
    await run(t.engine.resume({ job: v.id }));
    await clock.adjust(ABANDONED_HOLD_MS / 2);
    await until(() => t.jobs.get(v.id)?.state === "failed", 5000);
    expect(t.jobs.get(v.id)).toMatchObject(stuck);
    await t.close();
    await clock.close();
  });

  test("a_hold_that_expires_while_paused_fails_the_job_at_its_resume", async () => {
    const clock = await testClock();
    const { v, fake, second } = await heldAcrossRestart(clock);
    await run(second.engine.pause({ job: v.id }));
    await clock.adjust(ABANDONED_HOLD_MS);
    await settle();
    expect(second.jobs.get(v.id)?.state).toBe("paused");
    expect([...new EngineStateStore(second.control).holds().keys()]).toEqual([v.id]);
    await run(second.engine.resume({ job: v.id }));
    await clock.adjust(1);
    await until(() => second.jobs.get(v.id)?.state === "failed", 5000);
    expect(second.jobs.get(v.id)).toMatchObject(stuck);
    expect(fake.spawns).toHaveLength(0);
    await second.close();
    await clock.close();
  });

  test("a_crash_as_a_hold_expires_keeps_the_hold", async () => {
    const data = serverData();
    const clock = await testClock();
    const first = await testEngine({ serverData: data, clock: clock.clock, jobHost: abandonedThenOk("test.echo").factory });
    const v = await first.submit("test.echo", { value: 1 });
    await until(() => first.jobs.get(v.id)?.state === "queued");
    // The process dies at the job's terminal write (the fault between the hold's end and the job's).
    const real = JobStore.prototype.transition;
    const spy = vi.spyOn(JobStore.prototype, "transition").mockImplementation(function (this: JobStore, id, to, patch) {
      if (id === v.id && to === "failed") throw new Error("injected crash");
      return real.call(this, id, to, patch);
    });
    await clock.adjust(ABANDONED_HOLD_MS);
    await settle();
    await first.crash();
    spy.mockRestore();
    const fake = scripted("test.echo", succeeds);
    const second = await testEngine({ serverData: data, clock: clock.clock, jobHost: fake.factory });
    await clock.adjust(1);
    await until(() => second.jobs.get(v.id)?.state === "failed", 5000);
    expect(second.jobs.get(v.id)).toMatchObject(stuck);
    expect(fake.spawns).toHaveLength(0);
    expect(new EngineStateStore(second.control).holds().size).toBe(0);
    await second.close();
    await clock.close();
  });

  test("close_cancels_the_hold_timers_and_keeps_their_rows", async () => {
    const clock = await testClock();
    const t = await testEngine({ clock: clock.clock, jobHost: abandonedThenOk("test.echo").factory });
    const v = await t.submit("test.echo", { value: 1 });
    await until(() => t.jobs.get(v.id)?.state === "queued");
    await run(t.engine.close());
    await clock.adjust(ABANDONED_HOLD_MS);
    await settle();
    expect(t.jobs.get(v.id)?.state).toBe("queued");
    expect([...new EngineStateStore(t.control).holds().keys()]).toEqual([v.id]);
    await t.close();
    await clock.close();
  });
});

describe("CTRL-J6: queued rows of an unknown kind", () => {
  test("fail_after_the_grace_unless_their_kind_registers", async () => {
    const data = serverData();
    const control = openControlStore(data, { serverId: "sid-test", checkpoint: false });
    const store = new JobStore(control);
    const row = (kind: string) => store.insert({ kind, kindVersion: 1, family: "test", params: { value: 1 }, owner: OWNER, priority: "normal", maxAttempts: 3 });
    const gone = row("test.gone");
    const late = row("test.late");
    await control.close();
    const clock = await testClock();
    const t = await testEngine({ serverData: data, clock: clock.clock, jobHost: scripted("test.late", succeeds).factory });
    const engine = t.engine as Engine;
    engine.kinds.registerKind({ ...engine.kinds.kind("test.echo"), kind: "test.late" } as never);
    await clock.adjust(UNKNOWN_KIND_GRACE_MS - 1000);
    expect(t.jobs.get(gone.id)?.state).toBe("queued");
    await clock.adjust(1000);
    expect(await t.wait(gone.id)).toMatchObject({ state: "failed", error: { code: "JOB_KIND_UNKNOWN", details: { kind: "test.gone" } } });
    expect(await t.wait(late.id)).toMatchObject({ state: "succeeded" });
    await t.close();
    await clock.close();
  });
});

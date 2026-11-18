// Readiness audit CTRL-J7: an isolation run spends no attempt, so a graceful close or a pause
// that stops one refunds nothing: the job keeps the attempt that crashed into isolation. Only
// a run whose outcome continues isolation is free: a retry of an isolation run, and an
// isolation run a crash of `finisherd` interrupted, each spend one (audit-p review B1).
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Hello, HostMsg, JobSpawnRequest } from "@finisher/core-types";
import { afterEach, describe, expect, test } from "vitest";
import { openControlStore } from "../../src/control/db.ts";
import { JobStore } from "../../src/jobs/store.ts";
import { FakeHost, recordingHost } from "../support/fake-host.ts";
import { closeTestEngines, run, testClock, testEngine, until, waitThroughBackoff } from "../support/jobs.ts";

const scratch: string[] = [];
afterEach(async () => {
  await closeTestEngines();
  for (const d of scratch.splice(0)) rmSync(d, { recursive: true, force: true });
});

function serverData(): string {
  const d = mkdtempSync(join(tmpdir(), "fin-iso-attempts-"));
  scratch.push(d);
  return d;
}

/** A row read from the server data after its engine closed. */
function rowAfter(data: string, id: string) {
  const control = openControlStore(data, { serverId: "sid-test", checkpoint: false });
  try {
    return new JobStore(control).row(id);
  } finally {
    void control.close();
  }
}

/** `a` crashes its run; the isolation run of `a` alone sleeps long enough to be stopped. */
const PARAMS = { items: ["a", "b"], poison: ["a"], how: "abort", itemMs: 1500 };

async function engineAt(data: string) {
  const sent: Array<{ proc: number; msg: HostMsg }> = [];
  const t = await testEngine({ serverData: data, jobHost: recordingHost([] as JobSpawnRequest[], sent) });
  const starts = (): Array<{ items: string[]; attempt: number }> =>
    sent.flatMap((s) => (s.msg.t === "start" ? [{ items: (s.msg.job.params as { items: string[] }).items, attempt: s.msg.job.attempt }] : []));
  return { t, starts };
}

describe("CTRL-J7: a stopped isolation run refunds nothing", () => {
  test.skipIf(process.platform === "win32")("a_close_mid_isolation_keeps_the_crashed_attempt", async () => {
    const data = serverData();
    const first = await engineAt(data);
    const v = await first.t.submit("test.crash", PARAMS);
    // The first run crashes inside `a`; the isolation run of `a` alone starts at once.
    await until(() => first.starts().length >= 2 && first.t.jobs.get(v.id)?.state === "running");
    expect(first.starts()[1]?.items).toEqual(["a"]);
    expect(first.t.jobs.get(v.id)?.attempts).toBe(1);
    await first.t.close();
    expect(rowAfter(data, v.id)).toMatchObject({ state: "queued", attempts: 1 });

    const second = await engineAt(data);
    const done = await second.t.wait(v.id);
    expect(done).toMatchObject({ state: "succeeded", attempts: 1 });
    expect(done.itemErrors?.map((e) => e.item)).toEqual(["a"]);
    // Every isolation run is the first attempt's.
    expect([...first.starts(), ...second.starts()].map((s) => s.attempt)).toEqual(new Array(first.starts().length + second.starts().length).fill(1));
  });

  test.skipIf(process.platform === "win32")("a_pause_mid_isolation_keeps_the_crashed_attempt", async () => {
    const { t, starts } = await engineAt(serverData());
    const v = await t.submit("test.crash", PARAMS);
    await until(() => starts().length >= 2 && t.jobs.get(v.id)?.state === "running");
    await run(t.engine.pause({ job: v.id }));
    await until(() => t.jobs.get(v.id)?.state === "paused");
    expect(t.jobs.get(v.id)).toMatchObject({ state: "paused", attempts: 1 });
    await run(t.engine.resume({ job: v.id }));
    expect(await t.wait(v.id)).toMatchObject({ state: "succeeded", attempts: 1 });
  });
});

const hello: Hello = { v: 1, minor: 0, role: "worker", family: "test", kinds: [{ kind: "test.crash", version: 1 }], warm: false, pid: 1 };

/**
 * A `test.crash` worker whose first run begins `a` and crashes (isolation starts with `a`
 * alone); each later run is `later(host, proc, job)`. `starts` records each run's attempt.
 */
function crashThen(later: (host: FakeHost, proc: number, job: string) => void): { fake: FakeHost; starts: number[] } {
  const starts: number[] = [];
  const fake = new FakeHost((host, proc) => host.emit({ type: "hello", proc, hello }));
  fake.onSend = (host, proc, msg: HostMsg) => {
    if (msg.t !== "start") return;
    const job = msg.job.id;
    starts.push(msg.job.attempt);
    if (starts.length > 1) return later(host, proc, job);
    host.emit({ type: "message", proc, msg: { t: "begin", job, item: "a" } });
    host.exit(proc, { reason: "exited", code: 1 });
  };
  return { fake, starts };
}

describe("audit-p review B1: isolation retries are bounded", () => {
  test("an_isolation_run_retried_with_backoff_spends_an_attempt", async () => {
    const clock = await testClock();
    const { fake, starts } = crashThen((host, proc, job) => {
      host.emit({ type: "message", proc, msg: { t: "error", job, error: { code: "IO_ERROR", message: "disk", retry: "backoff" } } });
      host.exit(proc, { reason: "exited", code: 0 });
    });
    const t = await testEngine({ jobHost: fake.factory, clock: clock.clock });
    const v = await t.submit("test.crash", { items: ["a", "b"], how: "exit" }, { maxAttempts: 2 });
    // The crash (attempt 1), its isolation run retried with backoff (attempt 2), that retry: no more.
    const done = await waitThroughBackoff(t, clock, v.id, [], 8000).catch((e: Error) => {
      throw new Error(`${e.message}: ${starts.length} starts, ${JSON.stringify(t.jobs.get(v.id))}`);
    });
    expect(done).toMatchObject({ state: "failed", attempts: 2, error: { code: "IO_ERROR" } });
    expect(starts).toEqual([1, 1, 2]);
    await clock.close();
  });

  test("an_isolation_run_a_crash_interrupted_spends_an_attempt", async () => {
    // The isolation run never answers: `finisherd` dies under it.
    const first = crashThen(() => {});
    const a = await testEngine({ jobHost: first.fake.factory, keepData: true });
    const v = await a.submit("test.crash", { items: ["a", "b"], how: "exit" }, { maxAttempts: 2 });
    await until(() => first.starts.length === 2 && a.jobs.get(v.id)?.state === "running");
    expect(a.jobs.get(v.id)?.attempts).toBe(1);
    await a.crash();
    // The next start counts the interrupted isolation run: no attempt is left.
    const second = crashThen((host, proc, job) => {
      host.emit({ type: "message", proc, msg: { t: "result", job, value: {} } });
      host.exit(proc, { reason: "exited", code: 0 });
    });
    const b = await testEngine({ jobHost: second.fake.factory, serverData: a.serverData });
    scratch.push(a.serverData);
    expect(await b.wait(v.id)).toMatchObject({ state: "interrupted", attempts: 2, error: { code: "JOB_INTERRUPTED" } });
    expect(second.starts).toEqual([]);
  });
});

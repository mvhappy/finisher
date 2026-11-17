// Readiness audit CTRL-J7: an isolation run spends no attempt, so a graceful close or a pause
// that stops one refunds nothing: the job keeps the attempt that crashed into isolation.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { HostMsg, JobSpawnRequest } from "@finisher/core-types";
import { afterEach, describe, expect, test } from "vitest";
import { openControlStore } from "../../src/control/db.ts";
import { JobStore } from "../../src/jobs/store.ts";
import { recordingHost } from "../support/fake-host.ts";
import { closeTestEngines, run, testEngine, until } from "../support/jobs.ts";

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

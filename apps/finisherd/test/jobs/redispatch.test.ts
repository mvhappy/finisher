// A run the policy dispatches again in the same turn (the next isolation run, an at-once retry)
// is still reachable by cancel, pause and close (readiness audit CTRL-J1), and a stop asked
// while the post-failure `resourceHealthy` hook runs is honoured, not dropped by a re-queue
// (CTRL-J2). `test.crash` with `poison: [b]` runs [a b c d], crashes in b, runs [b] alone (it
// crashes: b is poisoned), then [c d], each dispatched at once from the run before it.
import type { HostMsg, JobSpawnRequest } from "@finisher/core-types";
import { Effect } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import { recordingHost } from "../support/fake-host.ts";
import { closeTestEngines, run, testEngine, until } from "../support/jobs.ts";

afterEach(closeTestEngines);

const letters = (s: string): string[] => s.split("");

async function recorded(opts: Parameters<typeof testEngine>[0] = {}) {
  const sent: Array<{ proc: number; msg: HostMsg }> = [];
  const t = await testEngine({ jobHost: recordingHost([] as JobSpawnRequest[], sent), ...opts });
  const runs = (): string[][] => sent.flatMap((s) => (s.msg.t === "start" ? [(s.msg.job.params as { items: string[] }).items] : []));
  return { t, runs };
}

/** Submits the poisoned batch and waits for its third run ([c d], slow) to start. */
async function inThirdRun(t: Awaited<ReturnType<typeof recorded>>["t"], runs: () => string[][]) {
  const v = await t.submit("test.crash", { items: letters("abcd"), poison: ["b"], how: "abort", itemMs: 1500 });
  await until(() => runs().length === 3 && t.jobs.row(v.id)?.state === "running");
  expect(runs()[2]).toEqual(["c", "d"]);
  return v.id;
}

describe("a run dispatched again in the same turn (CTRL-J1)", () => {
  test("cancel_reaches_a_redispatched_run", async () => {
    const { t, runs } = await recorded();
    const id = await inThirdRun(t, runs);
    const v = await run(t.engine.cancel(id));
    expect(v).toMatchObject({ state: "cancelled", error: { code: "JOB_CANCELLED" } });
  }, 60_000);

  test("pause_reaches_a_redispatched_run", async () => {
    const { t, runs } = await recorded();
    const id = await inThirdRun(t, runs);
    await run(t.engine.pause({ job: id }));
    expect(t.jobs.row(id)).toMatchObject({ state: "paused", pausedFrom: "running" });
    run(t.engine.resume({ job: id }));
    const done = await t.wait(id);
    expect(done.state).toBe("succeeded");
    expect(Object.keys((done.result as { items: object }).items).sort()).toEqual(["a", "c", "d"]);
  }, 60_000);

  test("graceful_close_reaches_a_redispatched_run", async () => {
    const { t, runs } = await recorded();
    const id = await inThirdRun(t, runs);
    await run(t.engine.close());
    // Stopped by the close and re-queued, not run to its end.
    expect(t.jobs.row(id)?.state).toBe("queued");
    expect(t.jobs.items(id).has("d")).toBe(false);
  }, 60_000);
});

describe("a stop during the post-failure resourceHealthy hook (CTRL-J2)", () => {
  /** An engine whose `test.crash` `resourceHealthy` waits for `release`; `asked` resolves once it runs. */
  async function gated() {
    let release!: () => void;
    let entered!: () => void;
    const gate = new Promise<void>((r) => (release = r));
    const asked = new Promise<void>((r) => (entered = r));
    const resourceHealthy = () =>
      Effect.promise(async () => {
        entered();
        await gate;
        return true;
      });
    const r = await recorded({ testKinds: { overrides: { "test.crash": { resourceHealthy } } } });
    const v = await r.t.submit("test.crash", { items: letters("abc"), poison: ["b"], how: "abort", itemMs: 300 });
    await asked;
    return { ...r, id: v.id, release };
  }

  test("cancel_during_resource_healthy_is_not_dropped", async () => {
    const { t, runs, id, release } = await gated();
    const cancelled = run(t.engine.cancel(id));
    await new Promise((r) => setTimeout(r, 50));
    release();
    expect(await cancelled).toMatchObject({ state: "cancelled", error: { code: "JOB_CANCELLED" } });
    expect(runs()).toHaveLength(1); // never re-queued
  }, 60_000);

  test("pause_during_resource_healthy_pauses_the_requeued_job", async () => {
    const { t, runs, id, release } = await gated();
    const paused = run(t.engine.pause({ job: id }));
    await new Promise((r) => setTimeout(r, 50));
    release();
    await paused;
    expect(t.jobs.row(id)?.state).toBe("paused");
    expect(runs()).toHaveLength(1); // the isolation run waits for the resume
  }, 60_000);
});

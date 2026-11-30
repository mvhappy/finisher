// A run the policy dispatches again in the same turn (the next isolation run, an at-once retry)
// is still reachable by cancel, pause and close (readiness audit CTRL-J1), and a stop asked
// while the post-failure `resourceHealthy` hook runs is honoured, not dropped by a re-queue
// (CTRL-J2). `test.crash` with `poison: [b]` runs [a b c d], crashes in b, runs [b] alone (it
// crashes: b is poisoned), then [c d], each dispatched at once from the run before it.
// The worker is scripted (`FakeHost`): what is tested is the engine's dispatch, so no run's end
// depends on how fast a loaded machine runs a real worker (#1006). The run of [c d] holds once
// `c` is acknowledged, until it is stopped.
import type { Hello, HostMsg, TestCrashParams } from "@finisher/core-types";
import { Effect } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import { FakeHost } from "../support/fake-host.ts";
import { closeTestEngines, run, type TestEngine, testEngine, until } from "../support/jobs.ts";

afterEach(closeTestEngines);

const letters = (s: string): string[] => s.split("");

const HELLO: Hello = { v: 1, minor: 0, role: "worker", family: "test", kinds: [{ kind: "test.crash", version: 1 }], warm: false, pid: 1 };

/** The item a run of more than one item holds at (before its `item`), answering only a stop. */
const HELD = "d";

/**
 * `test.crash` as fin-workers runs it: `begin` and `item` per item, death (`SIGABRT`) inside a
 * poison item, `result` at the end; a stop is answered `JOB_CANCELLED` and the process exits.
 */
function crashWorker(): FakeHost {
  const fake = new FakeHost((host, proc) => host.emit({ type: "hello", proc, hello: HELLO }));
  fake.onSend = (host, proc, msg: HostMsg) => {
    if (msg.t === "cancel") {
      host.emit({ type: "message", proc, msg: { t: "error", job: msg.job, error: { code: "JOB_CANCELLED", message: "the job was cancelled" } } });
      host.exit(proc, { reason: "exited", code: 0 });
      return;
    }
    if (msg.t !== "start") return;
    const job = msg.job.id;
    const p = msg.job.params as TestCrashParams;
    const done: string[] = [];
    for (const item of p.items) {
      host.emit({ type: "message", proc, msg: { t: "begin", job, item } });
      if (p.poison?.includes(item) === true) return host.exit(proc, { reason: "exited", signal: "abrt" });
      if (item === HELD && p.items.length > 1) return;
      host.emit({ type: "message", proc, msg: { t: "item", job, item, value: { item } } });
      done.push(item);
    }
    host.emit({ type: "message", proc, msg: { t: "result", job, value: { done } } });
    host.exit(proc, { reason: "exited", code: 0 });
  };
  return fake;
}

async function recorded(opts: Parameters<typeof testEngine>[0] = {}) {
  const fake = crashWorker();
  const t = await testEngine({ jobHost: fake.factory, ...opts });
  const runs = (): string[][] => fake.sent.flatMap((s) => (s.msg.t === "start" ? [(s.msg.job.params as TestCrashParams).items] : []));
  return { t, runs };
}

/** Submits the poisoned batch and waits for its third run ([c d], held at d) to have acknowledged c. */
async function inThirdRun(t: Awaited<ReturnType<typeof recorded>>["t"], runs: () => string[][]) {
  const v = await t.submit("test.crash", { items: letters("abcd"), poison: ["b"], how: "abort" });
  await until(() => runs().length === 3 && t.jobs.items(v.id).has("c"));
  expect(runs()[2]).toEqual(["c", "d"]);
  expect(t.jobs.row(v.id)?.state).toBe("running");
  return v.id;
}

describe("a run dispatched again in the same turn (CTRL-J1)", () => {
  test("cancel_reaches_a_redispatched_run", async () => {
    const { t, runs } = await recorded();
    const id = await inThirdRun(t, runs);
    const v = await run(t.engine.cancel(id));
    expect(v).toMatchObject({ state: "cancelled", error: { code: "JOB_CANCELLED" } });
  });

  test("pause_reaches_a_redispatched_run", async () => {
    const { t, runs } = await recorded();
    const id = await inThirdRun(t, runs);
    await run(t.engine.pause({ job: id }));
    expect(t.jobs.row(id)).toMatchObject({ state: "paused", pausedFrom: "running" });
    run(t.engine.resume({ job: id }));
    const done = await t.wait(id);
    expect(done.state).toBe("succeeded");
    expect(Object.keys((done.result as { items: object }).items).sort()).toEqual(["a", "c", "d"]);
    // The resume ran what was left, alone.
    expect(runs()[3]).toEqual(["d"]);
  });

  test("graceful_close_reaches_a_redispatched_run", async () => {
    const { t, runs } = await recorded();
    const id = await inThirdRun(t, runs);
    await run(t.engine.close());
    // Stopped by the close and re-queued, not run to its end.
    expect(t.jobs.row(id)?.state).toBe("queued");
    expect(t.jobs.items(id).has("d")).toBe(false);
  });
});

describe("a stop during the post-failure resourceHealthy hook (CTRL-J2)", () => {
  /**
   * The stop asked of `id`'s run, read from the engine's run control (the engine's own record,
   * so the hook is released only once the stop has reached the run, however slow the machine).
   */
  const stopOf = (t: TestEngine, id: string): { requested?: string; pauseRequested?: boolean } | undefined =>
    (t.engine as unknown as { runs: ReadonlyMap<string, { requested?: string; pauseRequested?: boolean }> }).runs.get(id);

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
    const v = await r.t.submit("test.crash", { items: letters("abc"), poison: ["b"], how: "abort" });
    await asked;
    return { ...r, id: v.id, release };
  }

  test("cancel_during_resource_healthy_is_not_dropped", async () => {
    const { t, runs, id, release } = await gated();
    const cancelled = run(t.engine.cancel(id));
    await until(() => stopOf(t, id)?.requested === "cancel");
    release();
    expect(await cancelled).toMatchObject({ state: "cancelled", error: { code: "JOB_CANCELLED" } });
    expect(runs()).toHaveLength(1); // never re-queued
  });

  test("pause_during_resource_healthy_pauses_the_requeued_job", async () => {
    const { t, runs, id, release } = await gated();
    const paused = run(t.engine.pause({ job: id }));
    await until(() => stopOf(t, id)?.pauseRequested === true);
    release();
    await paused;
    expect(t.jobs.row(id)?.state).toBe("paused");
    expect(runs()).toHaveLength(1); // the isolation run waits for the resume
  });
});

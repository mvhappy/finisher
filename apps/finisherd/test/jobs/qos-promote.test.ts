// A request that joins a running background job promotes it to utility QoS (spec 5 §6.2, Gitea
// #84): its worker gets `promote`, raises itself and from then its deadlines (the host's hung
// limit, the encoder's) are the utility ones. `test.qos` reports its class and the encoder
// deadline a 2 s base gets. A job the test must act on while it runs is held by `releaseFile`
// until `release` (#1027): without a gate a promote ends `test.qos` at once; a gated run stays
// alive and keeps observing promotion until its gate file is created, so no run time is a window.
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { afterEach, describe, expect, test } from "vitest";
import { closeTestEngines, hostOf, run, type TestEngine, testEngine, until } from "../support/jobs.ts";

afterEach(closeTestEngines);

const BACKGROUND = { "test.qos": { defaultPriority: "background", qos: "background", dedupe: () => "qos" } } as const;
/** What a background worker reports before any promotion: macOS lowers it; elsewhere nice 10, the class unchanged. */
const LOWERED = process.platform === "darwin" ? "background" : "default";
const SCALE = process.platform === "darwin" ? 20 : 1;

/** A utility spawn is never lowered: it reports `default` throughout, its deadlines unscaled. */
const UTILITY_SPAWN = { before: "default", class: "default", encoderHangMs: 2000 };

/** The QoS of each worker spawn the job host is asked for, in order; `first` runs before the first one goes out. */
function spawnQos(t: TestEngine, first: (job: string | undefined) => void = () => {}): string[] {
  const host = hostOf(t.engine);
  const spawn = host.spawn.bind(host);
  const seen: string[] = [];
  host.spawn = (group, req, listener, job) => {
    if (req.role === "worker") {
      if (seen.length === 0) first(job);
      seen.push(req.qos ?? "normal");
    }
    return spawn(group, req, listener, job);
  };
  return seen;
}

const GATE = "release";

/**
 * A running `test.qos` job held until `release`: it keeps observing `promote` (emitting progress
 * 1 once raised) until the regular gate file exists under `tmp/`, so no run time is a window.
 */
async function started(t: TestEngine, waitMs?: number): Promise<string> {
  const v = await t.submit("test.qos", waitMs === undefined ? { releaseFile: GATE } : { waitMs, releaseFile: GATE });
  await until(() => t.events.some((e) => e.type === "progress" && e.job.id === v.id && e.job.progress?.phase === "waiting_release"));
  return v.id;
}

/** Lets a held job end (a regular file in its `tmp/`, which attempts keep). */
function release(t: TestEngine, id: string): void {
  writeFileSync(join(t.serverData, "jobs", id, "tmp", GATE), "");
}

/** Once the job's worker has raised itself to utility (its progress of 1): a release no longer outruns the promote. */
async function raised(t: TestEngine, id: string): Promise<void> {
  await until(() => t.events.some((e) => e.type === "progress" && e.job.id === id && e.job.progress?.done === 1));
}

/** The processes the host sends `promote` to, in order. */
function promotes(t: TestEngine): number[] {
  const host = hostOf(t.engine);
  const send = host.send.bind(host);
  const promoted: number[] = [];
  host.send = (proc, msg) => {
    if (msg.t === "promote") promoted.push(proc);
    return send(proc, msg);
  };
  return promoted;
}

describe("promotion on join", () => {
  test("a_normal_request_joining_a_running_background_job_promotes_it", async () => {
    const t = await testEngine({ testKinds: { overrides: BACKGROUND } });
    const id = await started(t);
    const joined = await t.submit("test.qos", { releaseFile: GATE }, { priority: "normal" });
    expect(joined.id).toBe(id);
    await raised(t, id);
    release(t, id);
    const v = await t.wait(id);
    expect(v.state).toBe("succeeded");
    expect(v.result).toEqual({ before: LOWERED, class: "utility", encoderHangMs: 2000 });
  });

  test("a_background_resubmit_does_not_promote", async () => {
    const t = await testEngine({ testKinds: { overrides: BACKGROUND } });
    const promoted = promotes(t);
    const id = await started(t);
    expect((await t.submit("test.qos", { releaseFile: GATE })).id).toBe(id);
    release(t, id);
    const v = await t.wait(id);
    expect(v.result).toEqual({ before: LOWERED, class: LOWERED, encoderHangMs: 2000 * SCALE });
    // The release could outrun a wrong `promote`: none went out at all.
    expect(promoted).toEqual([]);
  });

  test("engine_promote_of_a_running_background_job_raises_it", async () => {
    const t = await testEngine({ testKinds: { overrides: BACKGROUND } });
    const id = await started(t);
    t.engine.promote(id);
    t.engine.promote(id); // idempotent
    await raised(t, id);
    release(t, id);
    const v = await t.wait(id);
    expect(v.result).toEqual({ before: LOWERED, class: "utility", encoderHangMs: 2000 });
  });

  test("a_normal_job_is_never_promoted", async () => {
    const t = await testEngine();
    const promoted = promotes(t);
    const id = await started(t);
    t.engine.promote(id);
    release(t, id);
    const done = await t.wait(id);
    expect(done.result).toEqual({ before: "default", class: "default", encoderHangMs: 2000 });
    expect(promoted).toEqual([]);
  });

  test("the_helpers_of_a_promoted_job_get_promote_too", async () => {
    const t = await testEngine({ testKinds: { overrides: { "test.helper": { defaultPriority: "background", qos: "background" } } } });
    const promoted = promotes(t);
    const v = await t.submit("test.helper", { releaseFile: GATE });
    await until(() => t.engine.workers().processes.filter((p) => p.job === v.id && p.pid !== undefined).length === 2);
    t.engine.promote(v.id);
    // The worker's goes out at once, or at its first event when it had none yet.
    await until(() => new Set(promoted).size === 2);
    release(t, v.id);
    expect((await t.wait(v.id)).state).toBe("succeeded");
  });

  test("a_normal_request_joining_a_queued_background_job_spawns_it_at_utility", async () => {
    const t = await testEngine({ testKinds: { overrides: BACKGROUND } });
    const qos = spawnQos(t);
    await run(t.engine.pause({ all: true }));
    const v = await t.submit("test.qos", { waitMs: 1000 });
    expect((await t.submit("test.qos", { waitMs: 1000 }, { priority: "normal" })).id).toBe(v.id);
    // The joiner's priority is the job's from now on (it is scheduled as a normal one).
    expect((await run(t.engine.get(v.id))).priority).toBe("normal");
    await run(t.engine.resume({ all: true }));
    const done = await t.wait(v.id);
    expect(done.result).toEqual(UTILITY_SPAWN);
    expect(qos).toEqual(["utility"]);
  });

  test("a_promoted_job_retries_at_utility", async () => {
    const t = await testEngine({ testKinds: { overrides: { "test.fail": { defaultPriority: "background", qos: "background" } } } });
    // Promoted while its first attempt runs: that attempt spawns at background, the retry at utility.
    const qos = spawnQos(t, (job) => job !== undefined && t.engine.promote(job));
    const v = await t.runJob("test.fail", { code: "GPU_DEVICE_LOST", retry: "fresh", failUntil: 1 }, { maxAttempts: 2 });
    expect(v.state).toBe("succeeded");
    expect(qos).toEqual(["background", "utility"]);
  });

  test("a_promoted_job_resumes_at_utility", async () => {
    const t = await testEngine({ testKinds: { overrides: { "test.qos": { ...BACKGROUND["test.qos"], resumable: true } } } });
    const qos = spawnQos(t);
    const id = await started(t);
    t.engine.promote(id);
    await run(t.engine.pause({ job: id }));
    expect((await run(t.engine.get(id))).state).toBe("paused");
    release(t, id);
    await run(t.engine.resume({ job: id }));
    const v = await t.wait(id);
    expect(v.result).toEqual(UTILITY_SPAWN);
    expect(qos).toEqual(["background", "utility"]);
  });

  test("a_job_promoted_while_paused_resumes_at_utility", async () => {
    const t = await testEngine({ testKinds: { overrides: BACKGROUND } });
    const qos = spawnQos(t);
    await run(t.engine.pause({ all: true }));
    const v = await t.submit("test.qos", { waitMs: 1000 });
    await run(t.engine.pause({ job: v.id }));
    t.engine.promote(v.id);
    await run(t.engine.resume({ all: true }));
    await run(t.engine.resume({ job: v.id }));
    expect((await t.wait(v.id)).result).toEqual(UTILITY_SPAWN);
    expect(qos).toEqual(["utility"]);
  });

  test("a_late_promotion_after_wait_ms_still_acknowledges_while_held", async () => {
    const t = await testEngine({ testKinds: { overrides: BACKGROUND } });
    // `waitMs: 0` expires before `started` returns; the gated worker must still observe a later promote.
    const id = await started(t, 0);
    const joined = await t.submit("test.qos", { waitMs: 0, releaseFile: GATE }, { priority: "normal" });
    expect(joined.id).toBe(id);
    await raised(t, id);
    release(t, id);
    const v = await t.wait(id);
    expect(v.state).toBe("succeeded");
    expect(v.result).toEqual({ before: LOWERED, class: "utility", encoderHangMs: 2000 });

    const id2 = await started(t, 0);
    t.engine.promote(id2);
    await raised(t, id2);
    release(t, id2);
    const v2 = await t.wait(id2);
    expect(v2.state).toBe("succeeded");
    expect(v2.result).toEqual({ before: LOWERED, class: "utility", encoderHangMs: 2000 });
  });

  test("an_invalid_release_file_is_refused", async () => {
    const t = await testEngine({ cores: 8 });
    const bads = ["", ".", "..", join(t.serverData, "outside"), "../outside", "sub/gate", "sub\\gate"];
    const results = await Promise.all(
      bads.map(async (bad) => ({ bad, v: await t.runJob("test.qos", { waitMs: 0, releaseFile: bad }) })),
    );
    for (const { bad, v } of results) {
      expect(v.state, `test.qos releaseFile=${JSON.stringify(bad)}`).toBe("failed");
      expect(v.error?.code, `test.qos releaseFile=${JSON.stringify(bad)}`).toBe("JOB_PARAMS_INVALID");
    }
    const helper = await t.runJob("test.helper", { releaseFile: "../outside" });
    expect(helper.state).toBe("failed");
    expect(helper.error?.code).toBe("JOB_PARAMS_INVALID");
  });
});

// A request that joins a running background job promotes it to utility QoS (spec 5 §6.2, Gitea
// #84): its worker gets `promote`, raises itself and from then its deadlines (the host's hung
// limit, the encoder's) are the utility ones. `test.qos` reports its class and the encoder
// deadline a 2 s base gets.
import { afterEach, describe, expect, test } from "vitest";
import { closeTestEngines, hostOf, type TestEngine, testEngine, until } from "../support/jobs.ts";

afterEach(closeTestEngines);

const BACKGROUND = { "test.qos": { defaultPriority: "background", qos: "background", dedupe: () => "qos" } } as const;
/** What a background worker reports before any promotion: macOS lowers it; elsewhere nice 10, the class unchanged. */
const LOWERED = process.platform === "darwin" ? "background" : "default";
const SCALE = process.platform === "darwin" ? 20 : 1;

async function started(t: TestEngine, wait: number): Promise<string> {
  const v = await t.submit("test.qos", { waitMs: wait });
  await until(() => t.events.some((e) => e.type === "progress" && e.job.id === v.id));
  return v.id;
}

describe("promotion on join", () => {
  test("a_normal_request_joining_a_running_background_job_promotes_it", async () => {
    const t = await testEngine({ testKinds: { overrides: BACKGROUND } });
    const id = await started(t, 15_000);
    const joined = await t.submit("test.qos", { waitMs: 15_000 }, { priority: "normal" });
    expect(joined.id).toBe(id);
    const v = await t.wait(id);
    expect(v.state).toBe("succeeded");
    expect(v.result).toEqual({ before: LOWERED, class: "utility", encoderHangMs: 2000 });
  });

  test("a_background_resubmit_does_not_promote", async () => {
    const t = await testEngine({ testKinds: { overrides: BACKGROUND } });
    const id = await started(t, 1500);
    expect((await t.submit("test.qos", { waitMs: 1500 })).id).toBe(id);
    const v = await t.wait(id);
    expect(v.result).toEqual({ before: LOWERED, class: LOWERED, encoderHangMs: 2000 * SCALE });
  });

  test("engine_promote_of_a_running_background_job_raises_it", async () => {
    const t = await testEngine({ testKinds: { overrides: BACKGROUND } });
    const id = await started(t, 15_000);
    t.engine.promote(id);
    t.engine.promote(id); // idempotent
    const v = await t.wait(id);
    expect(v.result).toEqual({ before: LOWERED, class: "utility", encoderHangMs: 2000 });
  });

  test("a_normal_job_is_never_promoted", async () => {
    const t = await testEngine();
    const v = await t.submit("test.qos", { waitMs: 1000 });
    await until(() => t.events.some((e) => e.type === "progress" && e.job.id === v.id));
    t.engine.promote(v.id);
    const done = await t.wait(v.id);
    expect(done.result).toEqual({ before: "default", class: "default", encoderHangMs: 2000 });
  });

  test("the_helpers_of_a_promoted_job_get_promote_too", async () => {
    const t = await testEngine({ testKinds: { overrides: { "test.helper": { defaultPriority: "background", qos: "background" } } } });
    const host = hostOf(t.engine);
    const send = host.send.bind(host);
    const promoted: number[] = [];
    host.send = (proc, msg) => {
      if (msg.t === "promote") promoted.push(proc);
      return send(proc, msg);
    };
    const v = await t.submit("test.helper", { delayMs: 3000 });
    await until(() => t.engine.workers().processes.filter((p) => p.job === v.id && p.pid !== undefined).length === 2);
    t.engine.promote(v.id);
    // The worker's goes out at once, or at its first event when it had none yet.
    await until(() => new Set(promoted).size === 2);
    expect((await t.wait(v.id)).state).toBe("succeeded");
  });
});

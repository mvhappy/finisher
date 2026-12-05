// A job waiting in prepare on a late policy (`policy-latch.ts`) when the server closes (8I review):
// the engine's close interrupts the wait (`cause: stopped`) and re-queues a resumable job without
// spending its attempt, so it resumes at the next start; aborting the latch first fails it for
// good (a prepare's failure is the job's). Hence `server.ts` aborts the latches only after the
// engine has closed.
import { Effect } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import type { HostMsg } from "@finisher/core-types";
import { policyLatch } from "../../src/policy-latch.ts";
import { FakeHost } from "../support/fake-host.ts";
import { closeTestEngines, testEngine, until } from "../support/jobs.ts";

afterEach(closeTestEngines);

/** A cold worker that answers each `start` with a result. */
function host(): FakeHost {
  const fake = new FakeHost((h, proc) => {
    h.emit({ type: "hello", proc, hello: { v: 1, minor: 0, role: "worker", family: "test", kinds: [{ kind: "test.warm", version: 1 }], warm: false, pid: 1000 + proc } });
  });
  fake.onSend = (h, proc, msg: HostMsg) => {
    if (msg.t !== "start") return;
    h.emit({ type: "message", proc, msg: { t: "result", job: msg.job.id, value: { value: null, pid: 1000 + proc, served: 1 } } });
    h.exit(proc, { reason: "exited", code: 0 });
  };
  return fake;
}

/** An engine whose `test.warm` prepare waits on `latch`; `entered` once a prepare is waiting. */
async function waitingEngine(serverData?: string) {
  const latch = policyLatch("a test policy");
  let entered = false;
  const t = await testEngine({
    ...(serverData === undefined ? {} : { serverData }),
    keepData: true,
    jobHost: host().factory,
    testKinds: { overrides: { "test.warm": { warm: false, resumable: true, prepare: () => Effect.andThen(Effect.sync(() => void (entered = true)), Effect.as(latch.wait(), { extra: {} })) } } },
  });
  return { t, latch, entered: () => entered };
}

describe("a prepare waiting on a late policy at close", () => {
  test("the engine closes first: the job is re-queued and resumes at the next start", async () => {
    const a = await waitingEngine();
    const v = await a.t.submit("test.warm", { value: 1 });
    await until(() => a.entered() || undefined, 10_000);
    await a.t.close();
    a.latch.abort();
    // The next start recovers it queued, its attempt not spent, and its prepare runs again.
    const b = await waitingEngine(a.t.serverData);
    expect(["queued", "running"]).toContain(b.t.jobs.row(v.id)?.state);
    await until(() => b.entered() || undefined, 10_000);
    b.latch.open();
    expect((await b.t.wait(v.id)).state).toBe("succeeded");
  });

  test("the latch aborted while the engine still runs fails the job for good (the order server.ts avoids)", async () => {
    const a = await waitingEngine();
    const v = await a.t.submit("test.warm", { value: 1 });
    await until(() => a.entered() || undefined, 10_000);
    a.latch.abort();
    expect(await a.t.wait(v.id)).toMatchObject({ state: "failed", error: { code: "SERVER_SHUTTING_DOWN" } });
  });
});

// A cold job's helpers (5C-1 plan Task 9b, Decision 39): spawned and attached before the worker,
// only their own files, a helper failure fails the job, they die with it and shut down after it.
import { readFileSync } from "node:fs";
import type { HostMsg, JobSpawnRequest } from "@finisher/core-types";
import { Effect } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import type { CallCtx } from "../../src/jobs/kinds.ts";
import { recordingHost } from "../support/fake-host.ts";
import { closeTestEngines, processGone, testEngine, until } from "../support/jobs.ts";
import { sandboxEnv, unconfinedHost, workerEnforced } from "../support/sandbox-env.ts";

afterEach(closeTestEngines);

const gone = processGone; // a zombie (killed, not reaped yet: load delays it) is gone

describe("helpers", () => {
  test("helpers_start_before_the_worker", async () => {
    const reqs: JobSpawnRequest[] = [];
    const sent: Array<{ proc: number; msg: HostMsg }> = [];
    const t = await testEngine({ jobHost: recordingHost(reqs, sent) });
    const v = await t.runJob("test.helper", { helper: "ok" });
    expect(v.state).toBe("succeeded");
    expect(v.result).toEqual({ helpers: ["test"] });
    expect(reqs.map((r) => r.role)).toEqual(["helper", "worker"]);
    // The helper was attached before the worker was even spawned, and the worker's start names it.
    const kinds = sent.map((s) => s.msg.t);
    expect(kinds.indexOf("attach")).toBeLessThan(kinds.indexOf("start"));
    const start = sent.find((s) => s.msg.t === "start")?.msg;
    expect(start?.t === "start" ? start.helpers : undefined).toEqual([{ id: "test", kind: "codec", files: ["out/helper.bin"] }]);
    expect(t.sink.done[0]).toMatchObject({ helpers: 1 });
  });

  test("helpers_only_get_their_files", async () => {
    const reqs: JobSpawnRequest[] = [];
    const sent: Array<{ proc: number; msg: HostMsg }> = [];
    const t = await testEngine({
      jobHost: recordingHost(reqs, sent),
      testKinds: {
        overrides: {
          "test.helper": {
            files: [
              { name: "out/helper.bin", bytes: 4096, mode: "readWrite" },
              { name: "out/worker-only.bin", bytes: 16, mode: "write" },
            ],
          },
        },
      },
    });
    expect((await t.runJob("test.helper", { helper: "ok" })).state).toBe("succeeded");
    const attach = sent.find((s) => s.msg.t === "attach")?.msg;
    expect(attach?.t === "attach" ? attach.files?.map((f) => f.name) : undefined).toEqual(["out/helper.bin"]);
    const start = sent.find((s) => s.msg.t === "start")?.msg;
    expect(start?.t === "start" ? start.files?.map((f) => f.name) : undefined).toEqual(["out/helper.bin", "out/worker-only.bin"]);
    // Its grants: its own temp directory and its own file; not the job directory (9b review L4).
    const helper = reqs.find((r) => r.role === "helper");
    expect(helper?.grants?.map((g) => g.mode)).toEqual(["readWrite", "readWrite"]);
    expect(helper?.cwd).toMatch(/helpers[\\/]test$/);
  });

  // A codec helper's request ring: the worker writes it, the helper only reads it (one writer).
  const RING = ["out/codec-test.requests", "out/codec-test.replies"];
  const ringHelper = (reqs: JobSpawnRequest[], sent: Array<{ proc: number; msg: HostMsg }>) =>
    testEngine({
      jobHost: recordingHost(reqs, sent),
      testKinds: {
        overrides: {
          "test.helper": {
            files: RING.map((name) => ({ name, bytes: 4096, mode: "readWrite" as const })),
            helpers: () => [{ kind: "codec", id: "test", profile: "worker", files: RING, read: ["out/codec-test.requests"] }],
          },
        },
      },
    });

  test("a_helper_reads_the_files_its_spec_makes_read_only", async (ctx) => {
    // Confined only: unconfined, the spawner refuses a helper granted a ring (the next test),
    // as on Windows until its worker row is ready (#189).
    const reqs: JobSpawnRequest[] = [];
    const sent: Array<{ proc: number; msg: HostMsg }> = [];
    const t = await ringHelper(reqs, sent);
    workerEnforced(t.engine.workers().caps, "a_helper_reads_the_files_its_spec_makes_read_only", ctx.skip);
    expect(await t.runJob("test.helper", { helper: "ok" })).toMatchObject({ state: "succeeded" });
    const helper = reqs.find((r) => r.role === "helper");
    expect(helper?.grants?.map((g) => g.mode)).toEqual(["readWrite", "read", "readWrite"]);
    const attach = sent.find((s) => s.msg.t === "attach")?.msg;
    expect(attach?.t === "attach" ? attach.files?.map((f) => [f.name, f.mode]) : undefined).toEqual([
      ["out/codec-test.requests", "read"],
      ["out/codec-test.replies", "readWrite"],
    ]);
    // The worker keeps its own modes.
    const start = sent.find((s) => s.msg.t === "start")?.msg;
    expect(start?.t === "start" ? start.files?.map((f) => f.mode) : undefined).toEqual(["readWrite", "readWrite"]);
  });

  test("unconfined_a_helper_granted_a_codec_ring_is_refused", async () => {
    // Nothing would keep the ring's one writer, so the spawner refuses the helper rather than
    // start it unconfined (fin-sandbox `needs_confinement`); the worker never starts.
    unconfinedHost();
    const sent: Array<{ proc: number; msg: HostMsg }> = [];
    const t = await ringHelper([], sent);
    const v = await t.runJob("test.helper", { helper: "ok" }, { maxAttempts: 1 });
    // Spelled alike from the spawner (Linux, macOS) and from fin-node's `aclGrants` (Windows).
    expect(v).toMatchObject({
      state: "failed",
      error: { code: "SANDBOX_UNAVAILABLE", message: expect.stringMatching(/^spawner refused: SANDBOX_UNAVAILABLE: the worker profile .*codec ring .*runs confined only$/) },
    });
    expect(sent.map((s) => s.msg.t)).not.toContain("start");
  });

  test("a_helper_read_only_file_must_be_one_of_its_files", async () => {
    const reqs: JobSpawnRequest[] = [];
    const t = await testEngine({
      jobHost: recordingHost(reqs),
      testKinds: {
        overrides: {
          "test.helper": {
            helpers: () => [{ kind: "codec", id: "test", profile: "worker", files: ["out/helper.bin"], read: ["out/other.bin"] }],
          },
        },
      },
    });
    const v = await t.runJob("test.helper", { helper: "ok" }, { maxAttempts: 1 });
    expect(v).toMatchObject({ state: "failed", error: { code: "JOB_FAILED", details: { helper: "test", file: "out/other.bin" } } });
    expect(reqs.some((r) => r.role === "helper")).toBe(false);
  });

  test("a_helper_given_a_directory_fails_the_job_before_it_starts", async () => {
    // A kind's helpers may be a function of its params, so the engine refuses it too (#424 review).
    const reqs: JobSpawnRequest[] = [];
    const t = await testEngine({
      jobHost: recordingHost(reqs),
      testKinds: {
        overrides: {
          "test.helper": {
            files: [{ name: "out/scratch/", mode: "write" }],
            helpers: () => [{ kind: "codec", id: "test", profile: "worker", files: ["out/scratch/"] }],
          },
        },
      },
    });
    const v = await t.runJob("test.helper", { helper: "ok" }, { maxAttempts: 1 });
    expect(v).toMatchObject({ state: "failed", error: { code: "JOB_FAILED", details: { helper: "test", file: "out/scratch/" } } });
    expect(reqs.some((r) => r.role === "helper")).toBe(false);
  });

  test("helper_exit_early_is_helper_failed", async () => {
    const t = await testEngine();
    const v = await t.runJob("test.helper", { helper: "exitEarly", delayMs: 10_000 }, { maxAttempts: 1 });
    expect(v.state).toBe("failed");
    expect(v.error).toMatchObject({ code: "HELPER_FAILED", details: { helper: "test" } });
    expect(t.engine.workers().processes).toEqual([]);
    expect(t.sink.exits.find((e) => e.role === "helper")).toMatchObject({ helperKind: "codec", reason: "crashed" });
  });

  test.skipIf(process.platform === "win32")("helpers_die_with_the_job", async () => {
    // The helper starts a grandchild; the worker profile allows one process (7C plan Task 19, #424).
    unconfinedHost();
    let pids: { worker: number; mid: number; grandchild: number } | undefined;
    const t = await testEngine({
      testKinds: {
        overrides: {
          "test.helper": {
            onSucceeded: (ctx) =>
              Effect.promise(async () => {
                const fh = await ctx.open("out/helper.bin");
                try {
                  pids = JSON.parse((await fh.readFile("utf8")).replace(/\0+$/, "")) as typeof pids;
                } finally {
                  await fh.close();
                }
              }),
          },
        },
      },
    });
    const v = await t.runJob("test.helper", { helper: "spawn", delayMs: 300 });
    expect(v.state).toBe("succeeded");
    expect(pids?.grandchild).toBeGreaterThan(0);
    // The hook ran after the whole group was gone: the helper and its grandchild too.
    await until(() => gone(pids!.worker) && gone(pids!.grandchild), 10_000);
  });

  test.runIf(process.platform === "linux")("under_the_worker_row_a_helpers_error_is_its_own", async (ctx) => {
    // Confined, the `spawn` helper is refused its process and says so in an `error` about the
    // job it was attached to: the job fails with that error, not with a protocol error (#482).
    sandboxEnv({ ready: "worker,plugin" });
    const t = await testEngine();
    workerEnforced(t.engine.workers().caps, "under_the_worker_row_a_helpers_error_is_its_own", ctx.skip);
    const v = await t.runJob("test.helper", { helper: "spawn", delayMs: 10_000 }, { maxAttempts: 1 });
    expect(v.state).toBe("failed");
    expect(v.error).toMatchObject({
      code: "HELPER_FAILED",
      message: expect.stringMatching(/: fork: .*\(os error 1\)$/),
      details: { helper: "test", code: "IO_ERROR" },
    });
  });

  test("helpers_shut_down_after_result", async () => {
    const t = await testEngine();
    const v = await t.runJob("test.helper", { helper: "ok" });
    expect(v.state).toBe("succeeded");
    const helper = t.sink.exits.find((e) => e.role === "helper");
    // `shutdown` → exit 0, reported `done`, after it served the job.
    expect(helper).toMatchObject({ reason: "done", exitCode: 0, jobsServed: 1 });
  });

  test("helper_calls_reach_its_on_call", async () => {
    const calls: Array<{ ctx: CallCtx; method: string; params: unknown }> = [];
    const t = await testEngine({
      testKinds: {
        helper: {
          onCall: (ctx, method, params) =>
            Effect.sync(() => {
              calls.push({ ctx, method, params });
              return { ok: true };
            }),
        },
      },
    });
    const v = await t.runJob("test.helper", { helper: "call", delayMs: 300 });
    expect(v.state).toBe("succeeded");
    // An attempt the machine's load made fail (it is retried) called too: the one that ended the job is the one asserted.
    const last = calls.filter((c) => c.ctx.job.attempts === v.attempts);
    expect(last).toHaveLength(1);
    expect(last[0]).toMatchObject({ method: "test.echo", params: { from: "helper" }, ctx: { role: "helper", helper: { kind: "codec", id: "test" } } });
    expect(last[0]?.ctx.job.id).toBe(v.id);
  });

  test("a_helper_hang_is_reported_and_the_job_fails", async () => {
    const t = await testEngine({ timing: { hungMs: 1000 } });
    const v = await t.runJob("test.helper", { helper: "hang", delayMs: 10_000 }, { maxAttempts: 1 });
    expect(v.state).toBe("failed");
    expect(v.error).toMatchObject({ code: "HELPER_FAILED", details: { helper: "test", code: "WORKER_HUNG" } });
  });
});

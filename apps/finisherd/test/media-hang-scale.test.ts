// #1033: the media workers a test starts get the run's `FIN_TEST_HANG_SCALE` (#982), as the Rust
// media tests' workers do, so their encoder and decoder hang deadlines are scaled on a loaded host
// (a `media.proxy` job's 4 s per SVT-AV1 call was missed beside other tests: `ENCODER_HUNG`). The
// worker side (a test-hooks `fin-workers` scales by it) is `crates/fin-workers/tests/hang_scale_hook.rs`.
import type { Hello, JobSpawnRequest } from "@finisher/core-types";
import { testHooks } from "@finisher/fin-node";
import { afterEach, describe, expect, test } from "vitest";
import { type KindRegistry, type KindSpec, makeKindRegistry } from "../src/jobs/kinds.ts";
import { MEDIA_FAMILY, registerMediaFamily } from "../src/jobs/kinds/media.look.ts";
import { HANG_SCALE_FAMILY, testHangScaleEnv } from "../src/jobs/test-hang-scale.ts";
import { spawnRequest, type Worker } from "../src/jobs/warm-worker.ts";
import { FakeHost } from "./support/fake-host.ts";
import { closeTestEngines, testEngine } from "./support/jobs.ts";

afterEach(closeTestEngines);

/** A `media` kind without files or a `prepare`, warm or cold, that the fake worker below answers. */
const scripted = (kind: string, warm: boolean): KindSpec =>
  ({ kind, version: 1, family: MEDIA_FAMILY, scopes: [], resources: [], warm, defaultPriority: "interactive", qos: "normal", timeoutS: 60, stallS: 30, maxAttempts: 1 }) as unknown as KindSpec;
const KIND = "media.probeDeep";

describe("FIN_TEST_HANG_SCALE", () => {
  test("only a test-hooks build passes it, only to the media family, only when set", () => {
    const env = { FIN_TEST_HANG_SCALE: "150" };
    expect(HANG_SCALE_FAMILY).toBe(MEDIA_FAMILY);
    expect(testHangScaleEnv(MEDIA_FAMILY, env, true)).toEqual({ FIN_TEST_HANG_SCALE: "150" });
    // A release build never passes it (and a release `fin-workers` never reads it).
    expect(testHangScaleEnv(MEDIA_FAMILY, env, false)).toEqual({});
    // The test family's `test.qos` reports the deadline its QoS alone gives (`jobs/qos-promote.test.ts`).
    expect(testHangScaleEnv("test", env, true)).toEqual({});
    expect(testHangScaleEnv("library", env, true)).toEqual({});
    expect(testHangScaleEnv(MEDIA_FAMILY, {}, true)).toEqual({});
  });

  test("this run sets it, and fin-node is its test-hooks build", () => {
    expect(process.env.FIN_TEST_HANG_SCALE).toBe("150");
    expect(testHooks).toBeDefined();
  });

  test("a warm media worker is spawned with it", () => {
    const kinds = makeKindRegistry();
    registerMediaFamily(kinds);
    const family = kinds.family(MEDIA_FAMILY);
    if (family === undefined) throw new Error("no media family");
    const w = { family, key: "", program: family.program, dir: "/w", reads: [] } as unknown as Worker;
    expect(spawnRequest(w).env).toMatchObject({ FIN_TEST_HANG_SCALE: "150" });
  });

  // A media kind with a params type (the job host checks every kind's), run warm and cold.
  for (const warm of [false, true]) {
    test(`a ${warm ? "warm" : "cold"} media job's worker is spawned with it`, async () => {
      const spawned: JobSpawnRequest[] = [];
      const fake = new FakeHost((host, proc, req) => {
        spawned.push(req);
        const hello: Hello = { v: 1, minor: 0, role: "worker", family: MEDIA_FAMILY, kinds: [{ kind: KIND, version: 1 }], warm, pid: 1000 + proc };
        host.emit({ type: "hello", proc, hello });
      });
      fake.onSend = (host, proc, msg) => {
        if (msg.t !== "start") return;
        host.emit({ type: "message", proc, msg: { t: "result", job: msg.job.id, value: {} } });
        if (warm) host.emit({ type: "message", proc, msg: { t: "ready" } });
        else host.exit(proc, { reason: "exited", code: 0 });
      };
      const register = (r: KindRegistry) => {
        registerMediaFamily(r);
        r.registerKind(scripted(KIND, warm));
      };
      const t = await testEngine({ jobHost: fake.factory, register });
      expect(await t.runJob(KIND, { asset: "a1", fingerprint: "f1" })).toMatchObject({ state: "succeeded" });
      expect(spawned.map((r) => r.env?.FIN_TEST_HANG_SCALE)).toEqual(["150"]);
    });
  }
});

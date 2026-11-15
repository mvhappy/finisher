// 6D: the media GPU adapter is pinned by identity. The first `media.capabilities` answer (the
// worker's probe: the best of up to three enumerations) names the adapter, and `finisherd` passes
// it to every later media worker as `FIN_GPU_ADAPTER` (as the `hwenc` pool is sized from the same
// answer), so a worker whose enumeration dropped the dGPU refuses instead of drawing on the iGPU.
import type { Hello, JobSpawnRequest } from "@finisher/core-types";
import type { JobView } from "@finisher/contracts";
import { Effect } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import { FAMILY_ENV, type KindRegistry, type KindSpec, makeKindRegistry } from "../src/jobs/kinds.ts";
import { MEDIA_CAPABILITIES, mediaCapabilitiesKind } from "../src/jobs/kinds/media.capabilities.ts";
import { MEDIA_FAMILY, MEDIA_LOOK, registerMediaFamily } from "../src/jobs/kinds/media.look.ts";
import { spawnRequest, type Worker } from "../src/jobs/warm-worker.ts";
import { adapterMissingOf, adapterPin, mediaCapabilities, pinFirst } from "../src/media/caps.ts";
import { look, type MediaRpcDeps } from "../src/media/look.ts";
import { probeAtStart } from "../src/media/wiring.ts";
import { FakeHost } from "./support/fake-host.ts";
import { closeTestEngines, testEngine, until } from "./support/jobs.ts";

const OWNER = { kind: "person", id: "p1" } as const;

const gpu = (over: Record<string, unknown> = {}) => ({
  backend: "dx12",
  deviceType: "DiscreteGpu",
  name: "AMD Radeon RX 9070 XT",
  vendor: 0x1002,
  device: 0x7550,
  driverMajor: 32,
  software: false,
  adaptersSeen: 3,
  pick: "preferredType",
  pinned: true,
  pinSource: "probe",
  ...over,
});

const answer = (g: unknown) => ({ codecs: { video: [] }, gpu: g, worker: { version: "0", renderVersion: 2, sandbox: "none" } });

/** A registry with the media family, and an engine answering `media.capabilities` with `result`. */
function setup(result: unknown) {
  const kinds = makeKindRegistry();
  registerMediaFamily(kinds);
  const retired: string[] = [];
  const job = { id: "j1" } as JobView;
  const engine = {
    kinds,
    submit: () => Effect.succeed(job),
    wait: () => Effect.succeed([{ ...job, state: "succeeded", result } as unknown as JobView]),
    retireWarm: (family: string, match: (key: string) => boolean) => {
      if (match("any")) retired.push(family);
      return 1;
    },
  };
  return { kinds, engine, retired };
}

/** The environment a warm media worker of `kinds` is spawned with. */
function warmEnv(kinds: ReturnType<typeof makeKindRegistry>): Record<string, string> {
  const family = kinds.family(MEDIA_FAMILY);
  if (family === undefined) throw new Error("no media family");
  const w = { family, key: "", program: family.program, dir: "/w", reads: [] } as unknown as Worker;
  return { ...spawnRequest(w, kinds.familyEnv(MEDIA_FAMILY)).env };
}

const saved = { FIN_GPU_ADAPTER: process.env.FIN_GPU_ADAPTER, FIN_GPU: process.env.FIN_GPU };
afterEach(async () => {
  await closeTestEngines();
  for (const [name, value] of Object.entries(saved)) {
    if (value === undefined) delete process.env[name];
    else process.env[name] = value;
  }
});

/** A project with one empty timeline (a look at 0 is in range), for `look()` without a registry. */
const registry = {
  ensure: () => Effect.void,
  resolveBranch: (_p: string, branch: string) => Effect.succeed(branch),
  snapshot: () => Effect.succeed({ rev: 1, project: { timelines: [{ id: "tl1", tracks: [] }] } }),
} as unknown as MediaRpcDeps["registry"];
const LOOK = { projectId: "p1", at: ["0"] } as const;

/** A warm `media` kind without files or a `prepare`: what the scripted workers below serve. */
const scripted = (kind: string): KindSpec =>
  ({ kind, version: 1, family: MEDIA_FAMILY, scopes: [], resources: [], warm: true, defaultPriority: "interactive", qos: "normal", timeoutS: 60, stallS: 30, maxAttempts: 1 }) as unknown as KindSpec;
/** The early job: a warm media kind with a params type (the job host checks every kind's). */
const SLOW = "media.probeDeep";

/**
 * Scripted warm `media` workers: each answers `media.capabilities` with the RX 9070 XT, a
 * look with the `FIN_GPU_ADAPTER` it was spawned with, and holds a `media.probeDeep` job (any
 * media job started before the answer) until the test releases it.
 */
function mediaWorkers(slots = 1) {
  const pins = new Map<number, string | undefined>();
  const held: Array<() => void> = [];
  const fake = new FakeHost((host, proc, req: JobSpawnRequest) => {
    pins.set(proc, req.env?.FIN_GPU_ADAPTER);
    const hello: Hello = { v: 1, minor: 0, role: "worker", family: MEDIA_FAMILY, kinds: [MEDIA_CAPABILITIES, MEDIA_LOOK, SLOW].map((kind) => ({ kind, version: 1 })), warm: true, pid: 1000 + proc };
    host.emit({ type: "hello", proc, hello });
  });
  fake.onSend = (host, proc, msg) => {
    if (msg.t !== "start") return;
    const value = msg.job.kind === MEDIA_CAPABILITIES ? answer(gpu()) : { pin: pins.get(proc) ?? null };
    const done = () => {
      host.emit({ type: "message", proc, msg: { t: "result", job: msg.job.id, value } });
      host.emit({ type: "message", proc, msg: { t: "ready" } });
    };
    if (msg.job.kind === SLOW) held.push(done);
    else done();
  };
  const register = (r: KindRegistry) => {
    registerMediaFamily({ ...r, registerFamily: (f) => r.registerFamily(slots === 1 ? f : { ...f, warm: { slots } }) });
    r.registerKind(mediaCapabilitiesKind());
    r.registerKind(scripted(MEDIA_LOOK));
    r.registerKind(scripted(SLOW));
  };
  return { fake, pins, held, register };
}

describe("the media adapter pin", () => {
  test("FIN_GPU_ADAPTER is a variable the media family may take", () => {
    expect(FAMILY_ENV.has("FIN_GPU_ADAPTER")).toBe(true);
    const kinds = makeKindRegistry();
    registerMediaFamily(kinds);
    expect(kinds.family(MEDIA_FAMILY)?.env).toContain("FIN_GPU_ADAPTER");
    // Only a listed variable of a registered family.
    expect(() => kinds.setFamilyEnv(MEDIA_FAMILY, "PATH", "/x")).toThrow(/not one of/);
    expect(() => kinds.setFamilyEnv("nosuch", "FIN_GPU_ADAPTER", "dx12:1:2")).toThrow(/unknown family/);
  });

  test("the pin is the answer's adapter, never a software one", () => {
    expect(adapterPin(answer(gpu()))).toBe("dx12:1002:7550");
    expect(adapterPin(answer(gpu({ backend: "vulkan", vendor: 0x10de, device: 0x2684 })))).toBe("vulkan:10de:2684");
    expect(adapterPin(answer(gpu({ software: true })))).toBeUndefined();
    expect(adapterPin(answer(null))).toBeUndefined();
    expect(adapterPin({})).toBeUndefined();
    expect(adapterPin(answer(gpu({ vendor: "x" })))).toBeUndefined();
  });

  test("the media family env gains the pin after capabilities, and warm workers are renewed", async () => {
    delete process.env.FIN_GPU_ADAPTER;
    const { kinds, engine, retired } = setup(answer(gpu()));
    expect(warmEnv(kinds).FIN_GPU_ADAPTER).toBeUndefined();
    await Effect.runPromise(mediaCapabilities({ engine })(OWNER));
    expect(warmEnv(kinds).FIN_GPU_ADAPTER).toBe("dx12:1002:7550");
    expect(kinds.familyEnv(MEDIA_FAMILY)).toEqual({ FIN_GPU_ADAPTER: "dx12:1002:7550" });
    // The workers spawned before the pin (the probe's own among them) go, so every later look
    // runs pinned.
    expect(retired).toEqual([MEDIA_FAMILY]);
  });

  test("an operator's FIN_GPU_ADAPTER wins, and none turns the host pin off", async () => {
    for (const own of ["vulkan:10de:2684", "none"]) {
      process.env.FIN_GPU_ADAPTER = own;
      const { kinds, engine, retired } = setup(answer(gpu({ pinSource: "env" })));
      await Effect.runPromise(mediaCapabilities({ engine })(OWNER));
      expect(kinds.familyEnv(MEDIA_FAMILY)).toEqual({});
      expect(warmEnv(kinds).FIN_GPU_ADAPTER).toBe(own);
      expect(retired).toEqual([]);
    }
  });

  test("a software or missing GPU pins nothing", async () => {
    delete process.env.FIN_GPU_ADAPTER;
    for (const g of [gpu({ software: true, pinned: false, pinSource: "none" }), null]) {
      const { kinds, engine, retired } = setup(answer(g));
      await Effect.runPromise(mediaCapabilities({ engine })(OWNER));
      expect(kinds.familyEnv(MEDIA_FAMILY)).toEqual({});
      expect(retired).toEqual([]);
    }
  });

  // 6D review S1: a look is never submitted before the first capability answer (unless
  // `FIN_GPU=software`), so it cannot run on a worker spawned before the pin.
  test("a look waits for the capability answer unless FIN_GPU is software", async () => {
    for (const [gpuEnv, want] of [
      [undefined, ["caps", MEDIA_LOOK]],
      ["dx12", ["caps", MEDIA_LOOK]],
      [" Software ", [MEDIA_LOOK]],
    ] as const) {
      if (gpuEnv === undefined) delete process.env.FIN_GPU;
      else process.env.FIN_GPU = gpuEnv;
      const order: string[] = [];
      const job = { id: "j1", state: "succeeded", result: { frames: [] } } as unknown as JobView;
      const engine = {
        submit: (_o: unknown, spec: { kind: string }) => Effect.sync(() => (order.push(spec.kind), job)),
        wait: () => Effect.succeed([job]),
      };
      const capabilities = () => Effect.sync(() => (order.push("caps"), {}));
      await Effect.runPromise(look({ registry, engine, capabilities }, OWNER, LOOK));
      expect(order, String(gpuEnv)).toEqual(want);
      expect(pinFirst(), String(gpuEnv)).toBe(want.length === 2);
    }
  });

  test("the server asks for the capabilities at start whenever the answer may pin a GPU", () => {
    expect(probeAtStart(0, {}, false)).toBe(true);
    expect(probeAtStart(0, { FIN_GPU: "dx12" }, false)).toBe(true);
    expect(probeAtStart(0, { FIN_GPU: "software" }, false)).toBe(false);
    // Libraries need it for their proxies (6B-1 Task 14), whatever the adapter.
    expect(probeAtStart(2, { FIN_GPU: "software" }, false)).toBe(true);
    // Test servers each start one only with libraries (as the shader-cache warm-up, `FIN_SHADER_CACHE`).
    expect(probeAtStart(0, {}, true)).toBe(false);
  });

  // S1 through the engine: a worker spawned before the answer (busy with another media job)
  // finishes that job, then goes; every look, the ones asked for before the answer included,
  // runs on a worker spawned with the pin. With the media family's one warm slot the probe
  // waits behind that job; with two it runs beside it, and the answer lands while it is busy.
  for (const slots of [1, 2]) {
    test(`no look after the answer runs on a worker spawned before it (${slots} warm slots)`, async () => {
      delete process.env.FIN_GPU;
      delete process.env.FIN_GPU_ADAPTER;
      const m = mediaWorkers(slots);
      const t = await testEngine({ jobHost: m.fake.factory, register: m.register });
      const slow = await t.submit(SLOW, { asset: "a1", fingerprint: "f1" });
      await until(() => m.held.length > 0);
      const early = [...m.pins.keys()];
      expect(early.map((p) => m.pins.get(p))).toEqual([undefined]);
      const capabilities = mediaCapabilities({ engine: t.engine });
      const deps = { registry, engine: t.engine, capabilities };
      const asked = [0, 1, 2].map(() => Effect.runPromise(look(deps, OWNER, LOOK)));
      if (slots === 1) {
        // The looks (or, before them, the probe) queue behind the early job.
        await new Promise((r) => setTimeout(r, 100));
        for (const done of m.held.splice(0)) done();
      }
      expect(await Promise.all(asked)).toEqual([0, 1, 2].map(() => ({ pin: "dx12:1002:7550" })));
      // The early worker's job was not dropped: it finishes, then the worker goes.
      for (const done of m.held.splice(0)) done();
      expect(await t.wait(slow.id)).toMatchObject({ state: "succeeded" });
      await until(() => early.every((p) => !m.fake.alive(p)));
      expect(await Effect.runPromise(look(deps, OWNER, LOOK))).toEqual({ pin: "dx12:1002:7550" });
    });
  }

  // 6D review O4: a pin that stays missing through a job's retries is dropped, with a notice,
  // and so is the cached answer: the next capability answer pins again.
  test("a pinned adapter missing through a job's retries drops the pin and the cached answer", async () => {
    delete process.env.FIN_GPU_ADAPTER;
    const { kinds, engine, retired } = setup(answer(gpu()));
    let asked = 0;
    const counted = { ...engine, submit: (...a: Parameters<typeof engine.submit>) => (asked++, engine.submit(...a)) };
    const logs: string[] = [];
    const caps = mediaCapabilities({ engine: counted, log: (m) => logs.push(m) });
    await Effect.runPromise(caps(OWNER));
    // Another adapter than the host's pin (a job of an earlier pin): nothing changes.
    caps.adapterMissing("vulkan:10de:2684");
    expect(kinds.familyEnv(MEDIA_FAMILY)).toEqual({ FIN_GPU_ADAPTER: "dx12:1002:7550" });
    caps.adapterMissing("dx12:1002:7550");
    expect(kinds.familyEnv(MEDIA_FAMILY)).toEqual({});
    expect(caps.current()).toBeUndefined();
    expect(retired).toEqual([MEDIA_FAMILY, MEDIA_FAMILY]);
    expect(logs).toEqual([expect.stringMatching(/dx12:1002:7550.*missing/)]);
    await Effect.runPromise(caps(OWNER));
    expect(asked).toBe(2);
    expect(kinds.familyEnv(MEDIA_FAMILY)).toEqual({ FIN_GPU_ADAPTER: "dx12:1002:7550" });
    // An operator's pin is theirs: a notice, nothing dropped.
    process.env.FIN_GPU_ADAPTER = "dx12:1002:7550";
    const own = setup(answer(gpu({ pinSource: "env" })));
    const ownLogs: string[] = [];
    const ownCaps = mediaCapabilities({ engine: own.engine, log: (m) => ownLogs.push(m) });
    await Effect.runPromise(ownCaps(OWNER));
    ownCaps.adapterMissing("dx12:1002:7550");
    expect(ownCaps.current()).toBeDefined();
    expect(own.retired).toEqual([]);
    expect(ownLogs).toEqual([expect.stringMatching(/FIN_GPU_ADAPTER/)]);
  });

  test("adapterMissingOf reads a media job that failed with its pinned adapter missing", () => {
    const failed = (over: Record<string, unknown>) =>
      ({ id: "j1", kind: MEDIA_LOOK, state: "failed", error: { code: "GPU_UNAVAILABLE", message: "x", details: { reason: "adapterMissing", wanted: "dx12:1002:7550" } }, ...over }) as unknown as JobView;
    expect(adapterMissingOf(failed({}))).toBe("dx12:1002:7550");
    expect(adapterMissingOf(failed({ kind: "media.thumbs" }))).toBe("dx12:1002:7550");
    expect(adapterMissingOf(failed({ state: "succeeded" }))).toBeUndefined();
    expect(adapterMissingOf(failed({ kind: "test.warm" }))).toBeUndefined();
    expect(adapterMissingOf(failed({ error: { code: "GPU_UNAVAILABLE", message: "x", details: { reason: "noAdapter" } } }))).toBeUndefined();
  });

  // 6D review O6: a cold spawn (`media.shaderCache` is one) gets the family's env too, and an
  // operator's own value still wins.
  test("a cold worker is spawned with the family env", async () => {
    const fake = new FakeHost((host, proc) => host.emit({ type: "hello", proc, hello: { v: 1, minor: 0, role: "worker", family: "test", kinds: [{ kind: "test.echo", version: 1 }], pid: 1000 + proc } }));
    fake.onSend = (host, proc, msg) => {
      if (msg.t !== "start") return;
      host.emit({ type: "message", proc, msg: { t: "result", job: msg.job.id, value: null } });
      host.exit(proc, { reason: "exited", code: 0 });
    };
    const t = await testEngine({ jobHost: fake.factory, testKinds: { families: { test: { env: ["FIN_GPU_ADAPTER"] } } } });
    t.engine.kinds.setFamilyEnv("test", "FIN_GPU_ADAPTER", "dx12:1002:7550");
    for (const [own, want] of [
      [undefined, "dx12:1002:7550"],
      ["none", "none"],
    ] as const) {
      if (own === undefined) delete process.env.FIN_GPU_ADAPTER;
      else process.env.FIN_GPU_ADAPTER = own;
      expect(await t.runJob("test.echo", { value: 1 })).toMatchObject({ state: "succeeded" });
      expect(fake.spawns.at(-1)?.env?.FIN_GPU_ADAPTER).toBe(want);
    }
  });
});

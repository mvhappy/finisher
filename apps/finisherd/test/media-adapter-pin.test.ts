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
import { adapterMissingOf, adapterPin, FAILED_KEEP_MS, mediaCapabilities, pinFirst } from "../src/media/caps.ts";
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

/** A v2 answer (6B-1 Task 8) with GPU `g`: final unless `provisional`. */
const answer = (g: unknown, provisional = false) => ({
  codecs: [],
  audio: [],
  encoders: [],
  excluded: [],
  dropped: [],
  provisional,
  gpu: g,
  worker: { version: "0", renderVersion: 2, sandbox: "none" },
});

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
const scripted = (kind: string, maxAttempts = 1): KindSpec =>
  ({ kind, version: 1, family: MEDIA_FAMILY, scopes: [], resources: [], warm: true, defaultPriority: "interactive", qos: "normal", timeoutS: 60, stallS: 30, maxAttempts }) as unknown as KindSpec;
/** The early job: a warm media kind with a params type (the job host checks every kind's). */
const SLOW = "media.probeDeep";

/**
 * Scripted warm `media` workers: each answers `media.capabilities` with the RX 9070 XT, a
 * look with the `FIN_GPU_ADAPTER` it was spawned with, and holds a `media.probeDeep` job (any
 * media job started before the answer) until the test releases it.
 */
function mediaWorkers(slots = 1, opts: { readonly missing?: boolean } = {}) {
  const pins = new Map<number, string | undefined>();
  const held: Array<() => void> = [];
  const fake = new FakeHost((host, proc, req: JobSpawnRequest) => {
    pins.set(proc, req.env?.FIN_GPU_ADAPTER);
    const hello: Hello = { v: 1, minor: 0, role: "worker", family: MEDIA_FAMILY, kinds: [{ kind: MEDIA_CAPABILITIES, version: mediaCapabilitiesKind().version }, ...[MEDIA_LOOK, SLOW].map((kind) => ({ kind, version: 1 }))], warm: true, pid: 1000 + proc };
    host.emit({ type: "hello", proc, hello });
  });
  fake.onSend = (host, proc, msg) => {
    if (msg.t !== "start") return;
    const pin = pins.get(proc);
    if (opts.missing === true && msg.job.kind === MEDIA_LOOK && pin !== undefined) {
      // The pinned adapter stays missing: `adapterMissing`, `retry: fresh`, and the worker exits,
      // so each attempt spawns another (a worker spawned without the pin would draw, on whatever
      // adapter it enumerated).
      const details = { reason: "adapterMissing", wanted: pin, seen: [], attempts: 5 };
      host.emit({ type: "message", proc, msg: { t: "error", job: msg.job.id, error: { code: "GPU_UNAVAILABLE", message: "pinned adapter missing", retry: "fresh", details } } });
      host.exit(proc, { reason: "exited", code: 0 });
      return;
    }
    const value = msg.job.kind === MEDIA_CAPABILITIES ? answer(gpu()) : { pin: pin ?? null };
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
    // As `media.look`: two attempts, the second on a fresh worker after `retry: fresh`.
    r.registerKind(scripted(MEDIA_LOOK, 2));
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

  // 6D re-check SF1: a pin that stays missing through a job's retries is a notice only, for the
  // host's pin as for an operator's. Dropping it sent queued jobs to unpinned workers, and a
  // re-probe under the same load could pin the iGPU for the run.
  test("a pinned adapter missing through a job's retries is a notice only: the pin, the answer and the workers stay", async () => {
    delete process.env.FIN_GPU_ADAPTER;
    const { kinds, engine, retired } = setup(answer(gpu()));
    let asked = 0;
    const counted = { ...engine, submit: (...a: Parameters<typeof engine.submit>) => (asked++, engine.submit(...a)) };
    const logs: string[] = [];
    const caps = mediaCapabilities({ engine: counted, log: (m) => logs.push(m) });
    await Effect.runPromise(caps(OWNER));
    // Another adapter than the host's pin (no pin of this run): nothing, not even a notice.
    caps.adapterMissing("vulkan:10de:2684");
    expect(logs).toEqual([]);
    for (let i = 0; i < 3; i++) caps.adapterMissing("dx12:1002:7550");
    expect(kinds.familyEnv(MEDIA_FAMILY)).toEqual({ FIN_GPU_ADAPTER: "dx12:1002:7550" });
    expect(caps.current()).toBeDefined();
    expect(retired).toEqual([MEDIA_FAMILY]);
    // One notice a run, however many jobs fail.
    expect(logs).toEqual([expect.stringMatching(/dx12:1002:7550.*missing.*stays/)]);
    await Effect.runPromise(caps(OWNER));
    expect(asked).toBe(1);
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

  // SF1 through the engine: looks whose pinned adapter stays missing (each fails after its fresh
  // retry, and the server hears of it as `wiring.ts` wires it) never send a job to a worker
  // spawned without the pin.
  test("a persistent adapterMissing never results in an unpinned spawn", async () => {
    delete process.env.FIN_GPU;
    delete process.env.FIN_GPU_ADAPTER;
    const m = mediaWorkers(1, { missing: true });
    const t = await testEngine({ jobHost: m.fake.factory, register: m.register });
    const logs: string[] = [];
    const capabilities = mediaCapabilities({ engine: t.engine, log: (s) => logs.push(s) });
    t.engine.onDone((job) => {
      const missing = adapterMissingOf(job);
      if (missing !== undefined) capabilities.adapterMissing(missing);
    });
    const deps = { registry, engine: t.engine, capabilities };
    for (let i = 0; i < 3; i++) {
      const e = await Effect.runPromise(Effect.flip(look(deps, OWNER, LOOK)));
      expect(e).toMatchObject({ code: "GPU_UNAVAILABLE", details: { reason: "adapterMissing", wanted: "dx12:1002:7550" } });
    }
    // Queued and later looks alike: three more submitted at once.
    const queued = await Promise.all([0, 1, 2].map(() => Effect.runPromise(Effect.flip(look(deps, OWNER, LOOK)))));
    expect(queued.map((e) => e.code)).toEqual(["GPU_UNAVAILABLE", "GPU_UNAVAILABLE", "GPU_UNAVAILABLE"]);
    const pins = m.fake.spawns.map((s) => s.env?.FIN_GPU_ADAPTER);
    // The probe's worker is the only one spawned before the pin; each fresh retry got the pin too.
    expect(pins[0]).toBeUndefined();
    expect(pins.slice(1)).toEqual(pins.slice(1).map(() => "dx12:1002:7550"));
    expect(pins.length).toBeGreaterThanOrEqual(1 + 6 * 2);
    expect(t.engine.list({}).jobs.filter((j) => j.kind === MEDIA_CAPABILITIES)).toHaveLength(1);
    expect(t.engine.kinds.familyEnv(MEDIA_FAMILY)).toEqual({ FIN_GPU_ADAPTER: "dx12:1002:7550" });
    expect(logs).toEqual([expect.stringMatching(/dx12:1002:7550/)]);
  });

  // 6D re-check O-a: concurrent first asks share one ask, so the answer's side effects (the
  // family env, the `hwenc` pool, the retire) run once.
  test("concurrent first asks share one ask: one job, one pin, one retire", async () => {
    delete process.env.FIN_GPU_ADAPTER;
    const { kinds, engine, retired } = setup(answer({ ...gpu() }));
    let submits = 0;
    let envSets = 0;
    let release: () => void = () => {};
    const gate = new Promise<void>((r) => (release = r));
    const slow = {
      ...engine,
      kinds: Object.assign(Object.create(kinds) as typeof kinds, { setFamilyEnv: (...a: Parameters<typeof kinds.setFamilyEnv>) => (envSets++, kinds.setFamilyEnv(...a)) }),
      submit: (...a: Parameters<typeof engine.submit>) => (submits++, engine.submit(...a)),
      wait: (...a: Parameters<typeof engine.wait>) => Effect.promise(() => gate).pipe(Effect.flatMap(() => engine.wait(...a))),
    };
    const caps = mediaCapabilities({ engine: slow });
    const asks = [0, 1, 2, 3, 4].map(() => Effect.runPromise(caps(OWNER)));
    await new Promise((r) => setTimeout(r, 10));
    release();
    const answers = await Promise.all(asks);
    expect(new Set(answers).size).toBe(1);
    expect(submits).toBe(1);
    expect(envSets).toBe(1);
    expect(retired).toEqual([MEDIA_FAMILY]);
  });

  // O-a through the engine: N looks before the first answer retire the early workers once, and
  // no worker spawned with the pin is killed.
  test("concurrent early looks retire once and kill no pinned worker", async () => {
    delete process.env.FIN_GPU;
    delete process.env.FIN_GPU_ADAPTER;
    const m = mediaWorkers(2);
    const t = await testEngine({ jobHost: m.fake.factory, register: m.register });
    let retires = 0;
    const engine = new Proxy(t.engine, {
      get: (target, prop) => {
        if (prop === "retireWarm") return (...a: Parameters<typeof t.engine.retireWarm>) => (retires++, target.retireWarm(...a));
        const v: unknown = Reflect.get(target, prop);
        return typeof v === "function" ? v.bind(target) : v;
      },
    });
    const capabilities = mediaCapabilities({ engine });
    const deps = { registry, engine, capabilities };
    const looks = await Promise.all([0, 1, 2, 3, 4, 5].map(() => Effect.runPromise(look(deps, OWNER, LOOK))));
    expect(looks).toEqual(looks.map(() => ({ pin: "dx12:1002:7550" })));
    expect(retires).toBe(1);
    const pinned = [...m.pins].filter(([, pin]) => pin !== undefined).map(([proc]) => proc);
    expect(pinned.length).toBeGreaterThan(0);
    expect(pinned.filter((p) => !m.fake.alive(p))).toEqual([]);
  });

  // 6D re-check O-c: a failed ask is kept for a short while, so each look does not pay a failed
  // `media.capabilities` job; after it the next call asks again.
  test("a failed ask is kept for 30 s, then asked again", async () => {
    delete process.env.FIN_GPU_ADAPTER;
    let clock = 1_000_000;
    let submits = 0;
    const failing = {
      submit: () => (submits++, Effect.succeed({ id: "j1" } as JobView)),
      wait: () => Effect.succeed([{ id: "j1", state: "failed", error: { code: "GPU_UNAVAILABLE", message: "missing", details: { reason: "adapterMissing" } } } as unknown as JobView]),
    };
    const caps = mediaCapabilities({ engine: failing, now: () => clock });
    const code = async () => (await Effect.runPromise(Effect.flip(caps(OWNER)))).code;
    expect(await code()).toBe("GPU_UNAVAILABLE");
    clock += FAILED_KEEP_MS - 1;
    expect(await code()).toBe("GPU_UNAVAILABLE");
    expect(submits).toBe(1);
    clock += 1;
    expect(await code()).toBe("GPU_UNAVAILABLE");
    expect(submits).toBe(2);
    expect(FAILED_KEEP_MS).toBe(30_000);
  });

  // The merge of 6D with 6B-1 Task 8: a provisional first answer is asked for again, and the
  // re-probe's answer (from a worker spawned with the pin) replaces it but never re-pins.
  test("a re-probe's answer keeps the first answer's pin", async () => {
    delete process.env.FIN_GPU_ADAPTER;
    const { kinds, engine, retired } = setup(undefined);
    const answers = [answer(gpu(), true), answer(gpu({ backend: "vulkan", vendor: 0x10de, device: 0x2684 }))];
    let asked = 0;
    const scripted = { ...engine, wait: () => Effect.succeed([{ id: "j1", state: "succeeded", result: answers[asked++] } as unknown as JobView]) };
    const timers: Array<() => void> = [];
    const caps = mediaCapabilities({ engine: scripted, schedule: (f) => (timers.push(f), () => undefined) });
    await Effect.runPromise(caps(OWNER));
    expect(kinds.familyEnv(MEDIA_FAMILY)).toEqual({ FIN_GPU_ADAPTER: "dx12:1002:7550" });
    expect(timers).toHaveLength(1);
    timers.shift()!();
    await until(() => asked === 2);
    await new Promise((r) => setTimeout(r, 0));
    expect(caps.current()).toBe(answers[1]);
    expect(kinds.familyEnv(MEDIA_FAMILY)).toEqual({ FIN_GPU_ADAPTER: "dx12:1002:7550" });
    expect(retired).toEqual([MEDIA_FAMILY]);
    expect(timers).toHaveLength(0);
  });

  // Review of the 6D merge S1: a provisional first answer with nothing to pin (a software GPU:
  // every hardware adapter lost under load) leaves the run unpinned; the re-probe that finds the
  // hardware GPU pins it, as the run's first pin (no pin is dropped or replaced).
  test("a re-probe pins when the first answer had nothing to pin", async () => {
    delete process.env.FIN_GPU_ADAPTER;
    const { kinds, engine, retired } = setup(undefined);
    const answers = [answer(gpu({ backend: "vulkan", deviceType: "Cpu", software: true }), true), answer(gpu())];
    let asked = 0;
    const owners: unknown[] = [];
    const scripted = {
      ...engine,
      submit: (owner: unknown) => (owners.push(owner), engine.submit()),
      wait: () => Effect.succeed([{ id: "j1", state: "succeeded", result: answers[asked++] } as unknown as JobView]),
    };
    const timers: Array<() => void> = [];
    const caps = mediaCapabilities({ engine: scripted, schedule: (f) => (timers.push(f), () => undefined) });
    await Effect.runPromise(caps(OWNER));
    expect(kinds.familyEnv(MEDIA_FAMILY)).toEqual({});
    expect(retired).toEqual([]);
    timers.shift()!();
    await until(() => asked === 2);
    await new Promise((r) => setTimeout(r, 0));
    expect(kinds.familyEnv(MEDIA_FAMILY)).toEqual({ FIN_GPU_ADAPTER: "dx12:1002:7550" });
    expect(retired).toEqual([MEDIA_FAMILY]);
    // Review O2: the re-probe is the server's own job; so is the first probe (7G Task 13 review):
    // it is shared by every concurrent caller, so no caller owns it (none can cancel it for the others).
    expect(owners).toEqual([{ kind: "system", id: "media" }, { kind: "system", id: "media" }]);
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

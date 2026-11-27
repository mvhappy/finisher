// `media.frames` (6B-2 plan Task 16, Decisions 14, 15 and 17): the kind, the RPC's cache hits,
// dedupe and GPU identity (the key carries the report's adapter; another identity is another
// entry; `adapterChanged` re-keys once; an answer without a driver identity is probed again; no
// GPU refuses), reach, and the entry's check at commit. The end-to-end rows run the real worker
// and cache on SwiftShader/lavapipe (`FIN_GPU=software`); a host without any adapter skips them
// (`FIN_REQUIRE_GPU=1` fails instead). The identity rows run the service over fakes.
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, JobView } from "@finisher/contracts";
import { type EntryMeta, type FeedGpu, type FramesParams, type FramesPlan, type GpuAdapter, SCHEMA_VERSION } from "@finisher/core-types";
import { Engine, mediaFeedGpu, mediaFramesPlan, validateJobParams } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterAll, afterEach, beforeAll, describe, expect, test } from "vitest";
import { finError, toFinError } from "../src/errors.ts";
import { MEDIA_FRAMES, framesDedupe, framesItems, mediaFramesKind } from "../src/jobs/kinds/media.frames.ts";
import { registerMediaKinds } from "../src/jobs/kinds/media.register.ts";
import { mediaCapabilities } from "../src/media/caps.ts";
import { checkFeedEntry, decodeFeedIndex } from "../src/media/frames-entry.ts";
import { type FramesServiceDeps, capabilityReprobe, makeFramesService } from "../src/media/frames.ts";
import { closeTestEngines, testEngine } from "./support/jobs.ts";
import { fakeFp2, inProject, makeAv1Fixture, projectLocation, testRoots } from "./support/media.ts";
import { closeCaches, openCache } from "./support/media-caches.ts";

const GPU_REQUIRED = process.env.FIN_REQUIRE_GPU === "1";
const OWNER = { kind: "local", id: "local" } as const;

let work: string;
let media: string;
const engines: Engine[] = [];

beforeAll(() => {
  process.env.FIN_GPU ??= "software";
  work = realpathSync(mkdtempSync(join(tmpdir(), "fin-frames-")));
  media = join(work, "clip.mp4");
  makeAv1Fixture(media, 12);
}, 600_000);

afterEach(async () => {
  await closeTestEngines();
  for (const e of engines.splice(0)) await e.close();
  await closeCaches();
});

afterAll(() => rmSync(work, { recursive: true, force: true }));

const run = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(e);
const fail = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(Effect.flip(e));

const ADAPTER: GpuAdapter = {
  backend: "vulkan",
  deviceType: "Cpu",
  name: "llvmpipe",
  vendor: 0x10005,
  device: 0,
  driverMajor: 25,
  software: true,
  adaptersSeen: 1,
  pick: "software",
  pinned: false,
  pinSource: "none",
  driverId: "0123456789abcdef",
};

const MEDIA_INFO = {
  container: "mp4",
  duration: "2/5",
  video: {
    codec: "av1",
    fourcc: "av01",
    bitDepth: 8,
    chroma: "yuv420",
    coded: { width: 160, height: 90 },
    display: { width: 160, height: 90 },
    rotation: 0,
    pixelAspect: "1",
    colour: { primaries: "bt709", transfer: "bt709", matrix: "bt709", range: "limited", siting: "left" },
    nominalRate: "30",
    vfr: false,
    frames: 12,
  },
};

const REPORT = (gpu: unknown = ADAPTER) => ({ gpu, codecs: [{ codec: "av1", bitDepth: 8, backends: [{ name: "dav1d", direction: "decode", hw: false }] }] });

/**
 * A capability answer that lets the fake re-probe end only once `n` requests have asked for it
 * (#596): a request asks right before it joins or starts the re-probe, with no wait between, so
 * every request is in before any probe ends, however slow the machine.
 */
function gate(n: number, report: unknown) {
  let asked = 0;
  let open!: () => void;
  const opened = new Promise<void>((r) => (open = r));
  return {
    capabilities: () =>
      Effect.sync(() => {
        if (++asked === n) open();
        return report;
      }),
    in: opened,
  };
}

/** A service over fakes: one project `p1` with video asset `a1` (fingerprint `fp`), the report `report`, jobs answered by `answer`. */
function fakes(opts: { report?: unknown; reprobed?: unknown; answer?: (params: FramesParams, n: number) => Partial<JobView>; wait?: (id: string) => Partial<JobView> | "timeout"; hits?: Set<string> } = {}) {
  const dir = mkdtempSync(join(work, "fake-"));
  writeFileSync(join(dir, "clip.mp4"), "x");
  const submitted: FramesParams[] = [];
  let reprobes = 0;
  let report: unknown = opts.report ?? REPORT();
  const deps: FramesServiceDeps = {
    registry: {
      ensure: (id: string) => (id === "p1" || id === "p2" ? Effect.void : Effect.fail(finError("PROJECT_NOT_FOUND", `no project ${id}`, { projectId: id }))),
      resolveBranch: (_: string, b: string) => Effect.succeed(b),
      // `p2` holds a video asset of its own, `b1`, which `p1` cannot reach.
      snapshot: (projectId: string) =>
        Effect.succeed({ rev: 1, project: { assets: { [projectId === "p2" ? "b1" : "a1"]: { kind: "media", location: projectLocation("clip.mp4"), fingerprint: "fp", video: { width: 160, height: 90 } } } }, generation: { incarnation: "i", n: 1 } }),
      dirOf: () => dir,
    } as never,
    engine: {
      submit: (_owner: unknown, req: { params: unknown }) => {
        const p = req.params as FramesParams;
        submitted.push(p);
        const v = { id: `j${submitted.length}`, kind: MEDIA_FRAMES, state: "succeeded", result: { items: {} }, ...opts.answer?.(p, submitted.length) };
        return Effect.succeed(v as JobView);
      },
      wait: (ids: ReadonlyArray<string>) => {
        const views = ids.map((id) => opts.wait?.(id) ?? {});
        if (views.includes("timeout")) return Effect.fail(finError("WAIT_TIMEOUT", "still running", { jobs: [...ids] }));
        return Effect.succeed(ids.map((id, i) => ({ id, kind: MEDIA_FRAMES, state: "succeeded", ...(views[i] as Partial<JobView>) })) as never);
      },
      get: () => Effect.die("unused"),
    } as never,
    capabilities: () => Effect.succeed(report),
    reprobe: () => {
      reprobes++;
      return Effect.succeed(opts.reprobed ?? REPORT());
    },
    cache: () =>
      ({
        lookup: async (key: string) => (opts.hits?.has(key) === true ? ({ key } as unknown as EntryMeta) : null),
        entryDir: (key: string) => (opts.hits?.has(key) === true ? join(dir, "entry") : null),
        serve: async () => undefined,
      }) as never,
    probe: async () => JSON.stringify({ media: MEDIA_INFO }),
  };
  const setReport = (r: unknown) => {
    report = r;
  };
  return { deps, dir, submitted, setReport, reprobes: () => reprobes, service: makeFramesService(deps) };
}

const STRIDE = { stride: { everyFrames: 1 } } as const;
const REQ = { projectId: "p1", asset: "a1", sample: STRIDE, wait: true } as const;

const planFor = (gpu: FeedGpu) =>
  mediaFramesPlan({ fingerprint: "fp", sample: STRIDE, gpu, sourceCodec: "av1", decoders: ["dav1d"], display: { width: 160, height: 90 }, sourceFrames: 12, duration: "2/5" });

describe("the kind", () => {
  const kind = () => mediaFramesKind({ serverData: "/sd", projects: { onBranch: () => Effect.die(0) }, cache: () => undefined });
  const params = (): FramesParams => {
    const gpu = mediaFeedGpu(ADAPTER)!;
    const p = planFor(gpu);
    return { source: { fingerprint: "fp", asset: "a1" }, sample: STRIDE, maxSide: p.maxSide, format: p.format, gpu, decoderClass: p.decoderClass, display: { width: 160, height: 90 }, frames: p.frames, chunks: p.chunks, key: p.key };
  };

  test("normal, cold, gpu, an item per chunk, identity by the cache key, poison remembered", () => {
    const k = kind();
    expect(k).toMatchObject({ kind: MEDIA_FRAMES, version: 1, family: "media", warm: false, defaultPriority: "normal", rememberPoison: true });
    expect((k.resources as () => unknown)()).toEqual(["gpu"]);
    expect(k.batch!.items(params())).toEqual(["0"]);
    expect(framesItems({ ...params(), chunks: 3 })).toEqual(["0", "1", "2"]);
    expect(k.batch!.restrict(params(), ["0"])).toEqual({ ...params(), only: ["0"] });
    expect(k.dedupe!(params())).toBe(framesDedupe(params()));
    expect(k.dedupe!(params())).toBe(JSON.stringify([MEDIA_FRAMES, params().key]));
    const files = k.files as (p: FramesParams) => ReadonlyArray<{ name: string }>;
    expect(files(params()).map((f) => f.name)).toEqual(["in/manifest.json", "in/inputs.json", "in/inputs.local.json", "out/"]);
  });

  test("params are fin-media's FramesParams: sizes, counts, chunks and the key are checked", () => {
    expect(validateJobParams(MEDIA_FRAMES, 1, params())).toMatchObject({ ok: true });
    expect(validateJobParams(MEDIA_FRAMES, 1, { ...params(), key: "x" })).toMatchObject({ ok: false });
    expect(validateJobParams(MEDIA_FRAMES, 1, { ...params(), maxSide: 4096 })).toMatchObject({ ok: false });
    expect(validateJobParams(MEDIA_FRAMES, 1, { ...params(), chunks: 2 })).toMatchObject({ ok: false });
    expect(validateJobParams(MEDIA_FRAMES, 1, { ...params(), only: ["9"] })).toMatchObject({ ok: false });
    expect(validateJobParams(MEDIA_FRAMES, 1, { ...params(), proxy: "x" })).toMatchObject({ ok: false });
  });
});

describe("request refusals", () => {
  const RATE = { rate: { fps: "10" } } as const;
  const CASES: ReadonlyArray<[Record<string, unknown>, string]> = [
    // Range.
    [{ maxSide: 1 }, "maxSide"],
    [{ sample: { stride: { everyFrames: 0 } } }, "sample.stride.everyFrames"],
    [{ sample: { times: { times: [] } } }, "sample.times.times"],
    [{ sample: { times: { times: ["-1/5"] } } }, "sample.times.times"],
    [{ sample: { rate: { fps: "0" } } }, "sample.rate.fps"],
    [{ range: { start: "0", end: "1" } }, "range"],
    [{ sample: RATE, range: { start: "1", end: "1" } }, "range"],
    // Shape.
    [{ maxSide: 70000 }, "maxSide"],
    [{ maxSide: 64.5 }, "maxSide"],
    [{ maxSide: "64" }, "maxSide"],
    [{ format: "rgba8" }, "format"],
    [{ sample: "x" }, "sample"],
    [{ sample: {} }, "sample"],
    [{ sample: { stride: { everyFrames: 1 }, rate: { fps: "1" } } }, "sample"],
    [{ sample: { stride: 2 } }, "sample.stride"],
    [{ sample: { stride: { everyFrames: 1, extra: 1 } } }, "sample.stride"],
    [{ sample: { stride: { everyFrames: -1 } } }, "sample.stride.everyFrames"],
    [{ sample: { stride: { everyFrames: 2.5 } } }, "sample.stride.everyFrames"],
    [{ sample: { times: { times: ["abc"] } } }, "sample.times.times"],
    [{ sample: { times: { times: "0" } } }, "sample.times.times"],
    [{ sample: { times: { times: ["+1"] } } }, "sample.times.times"],
    [{ sample: { rate: { fps: 10 } } }, "sample.rate.fps"],
    [{ sample: { rate: { fps: "2/4" } } }, "sample.rate.fps"],
    [{ sample: RATE, range: "0-1" }, "range"],
    [{ sample: RATE, range: { start: "x", end: "1" } }, "range.start"],
    [{ sample: RATE, range: { start: "0" } }, "range.end"],
  ];

  test("a request field the plan refuses, shape or range, is INVALID_REQUEST {field} as the RPC names it, and submits nothing (#254)", async () => {
    const f = fakes();
    for (const [over, field] of CASES) {
      const e = await fail(f.service.request(OWNER, { ...REQ, ...over } as never));
      expect(e, JSON.stringify(over)).toMatchObject({ code: "INVALID_REQUEST", details: { field } });
      expect(e.message.startsWith(`media.frames: ${field}: `), e.message).toBe(true);
      expect(e.message).not.toContain("params.");
      expect(e.fix).toBeTruthy();
    }
    expect(f.submitted).toEqual([]);
  });

  test("a bad request field is refused before anything is read or probed: never ORIGINALS_MISSING, never a capability job (#254)", async () => {
    const { driverId: _, ...old } = ADAPTER;
    const f = fakes({ report: REPORT(old) });
    const reads: string[] = [];
    const count = <A>(what: string, e: A): A => {
      reads.push(what);
      return e;
    };
    const service = makeFramesService({
      ...f.deps,
      registry: { ...f.deps.registry, ensure: (id: string) => count("ensure", f.deps.registry.ensure(id)), snapshot: (id: string, b: string) => count("snapshot", f.deps.registry.snapshot(id, b)) } as never,
      capabilities: (o) => count("capabilities", f.deps.capabilities(o)),
      reprobe: (o) => count("reprobe", f.deps.reprobe(o)),
      probe: (p) => count("probe", f.deps.probe!(p)),
    });
    // The original is offline too: the bad field answers first.
    rmSync(join(f.dir, "clip.mp4"));
    for (const [over, field] of CASES) {
      expect(await fail(service.request(OWNER, { ...REQ, ...over } as never))).toMatchObject({ code: "INVALID_REQUEST", details: { field } });
    }
    expect(reads).toEqual([]);
    expect(await fail(service.request(OWNER, REQ))).toMatchObject({ code: "ORIGINALS_MISSING" });
  });

  test("the plan itself refuses the request's fields as INVALID_REQUEST {field}, and only those: a host-filled field stays JOB_PARAMS_INVALID (#254)", () => {
    const gpu = mediaFeedGpu(ADAPTER)!;
    const base = { fingerprint: "fp", sample: STRIDE, gpu, sourceCodec: "av1", decoders: ["dav1d"], display: { width: 160, height: 90 }, sourceFrames: 12, duration: "2/5" };
    const thrown = (req: unknown): FinError => {
      try {
        mediaFramesPlan(req as never);
      } catch (e) {
        return toFinError(e);
      }
      throw new Error("planned");
    };
    for (const [over, field] of CASES) {
      expect(thrown({ ...base, ...over }), JSON.stringify(over)).toMatchObject({ code: "INVALID_REQUEST", details: { field } });
    }
    const e = thrown({ ...base, gpu: { ...gpu, driverId: "x" } });
    expect(e).toMatchObject({ code: "JOB_PARAMS_INVALID", details: { field: "gpu.driverId" } });
    expect(thrown({ ...base, gpu: { ...gpu, backend: "" } })).toMatchObject({ code: "JOB_PARAMS_INVALID", details: { field: "gpu.backend" } });
  });
});

describe("the GPU identity", () => {
  test("the key carries the pinned adapter's identity", async () => {
    const f = fakes();
    await run(f.service.request(OWNER, REQ));
    const gpu = mediaFeedGpu(ADAPTER)!;
    expect(f.submitted[0]!.gpu).toEqual(gpu);
    expect(f.submitted[0]!.gpu).toMatchObject({ backend: "vulkan", name: "llvmpipe", driverId: "0123456789abcdef" });
    expect(f.submitted[0]!.key).toBe(planFor(gpu).key);
  });

  test("a different GPU identity misses the cache", async () => {
    const pinned = mediaFeedGpu(ADAPTER)!;
    const hits = new Set([planFor(pinned).key]);
    // The pinned adapter's entry is cached: a hit (and `checkFeedEntry` of a missing entry fails, so the fake's `entryDir` must not be read).
    const other = { ...ADAPTER, driverId: "fedcba9876543210" };
    const f = fakes({ report: REPORT(other), hits });
    await run(f.service.request(OWNER, REQ));
    expect(f.submitted).toHaveLength(1);
    expect(f.submitted[0]!.key).not.toBe(planFor(pinned).key);
    expect(f.submitted[0]!.gpu.driverId).toBe("fedcba9876543210");
  });

  test("adapterChanged re-keys once, then fails", async () => {
    const actual: FeedGpu = { backend: "vulkan", name: "AMD Radeon RX 9070 XT", vendor: 0x1002, device: 0x7550, software: false, driverId: "00112233445566aa" };
    const changed = { state: "failed", error: { code: "GPU_UNAVAILABLE", message: "another GPU", details: { reason: "adapterChanged", actual } } } as Partial<JobView>;
    // The worker's GPU differs once: the request is planned again with its identity, and succeeds.
    const once = fakes({ answer: (_, n) => (n === 1 ? changed : {}) });
    const a = await run(once.service.request(OWNER, REQ));
    expect(once.submitted).toHaveLength(2);
    expect(once.submitted[1]!.gpu).toEqual(actual);
    expect(once.submitted[1]!.key).toBe(planFor(actual).key);
    expect(a).toMatchObject({ key: planFor(actual).key, state: "ready" });
    // The service remembers the worker's identity: the next request submits one job, keyed with it.
    const b = await run(once.service.request(OWNER, REQ));
    expect(once.submitted).toHaveLength(3);
    expect(once.submitted[2]!.gpu).toEqual(actual);
    expect(b).toMatchObject({ key: planFor(actual).key, state: "ready" });
    // It differs again: the request fails, no loop.
    const twice = fakes({ answer: () => changed });
    const e = await fail(twice.service.request(OWNER, REQ));
    expect(e).toMatchObject({ code: "GPU_UNAVAILABLE", details: { reason: "adapterChanged" } });
    expect(twice.submitted).toHaveLength(2);
  });

  test("an answer without driver_id is re-probed first", async () => {
    const { driverId: _, ...old } = ADAPTER;
    const f = fakes({ report: REPORT(old) });
    await run(f.service.request(OWNER, REQ));
    expect(f.reprobes()).toBe(1);
    expect(f.submitted[0]!.gpu.driverId).toBe("0123456789abcdef");
    // The probe answers without one too: refused before any job.
    const g = fakes({ report: REPORT(old), reprobed: REPORT(old) });
    expect(await fail(g.service.request(OWNER, REQ))).toMatchObject({ code: "GPU_UNAVAILABLE", details: { reason: "driverUnknown" } });
    expect(g.submitted).toHaveLength(0);
  });

  test("a re-probe's answer stands in for the cached one it replaced: the next request probes no more", async () => {
    const { driverId: _, ...old } = ADAPTER;
    // The cache serves a new object each ask (`annotate`), as here.
    const copies = (f: ReturnType<typeof fakes>, report: () => unknown) => makeFramesService({ ...f.deps, capabilities: () => Effect.succeed(structuredClone(report())) });
    const cached: unknown = REPORT(old);
    const f = fakes();
    const svc = copies(f, () => cached);
    await run(svc.request(OWNER, REQ));
    await run(svc.request(OWNER, { ...REQ, maxSide: 48 }));
    expect(f.reprobes()).toBe(1);
    expect(f.submitted.map((p) => p.gpu.driverId)).toEqual(["0123456789abcdef", "0123456789abcdef"]);
    // A probe that names no driver either is not asked again for that answer: driverUnknown at once.
    const g = fakes({ reprobed: REPORT(old) });
    let gCached: unknown = REPORT(old);
    const gSvc = copies(g, () => gCached);
    await fail(gSvc.request(OWNER, REQ));
    expect(await fail(gSvc.request(OWNER, REQ))).toMatchObject({ code: "GPU_UNAVAILABLE", details: { reason: "driverUnknown" } });
    expect(g.reprobes()).toBe(1);
    // A cached answer without a driver that names another GPU sets the kept probe aside: probed again.
    gCached = REPORT({ ...old, name: "another adapter" });
    await fail(gSvc.request(OWNER, REQ));
    expect(g.reprobes()).toBe(2);
  });

  test("a cached answer naming another GPU sets the kept re-probe aside: its own identity, or a probe of its own", async () => {
    const { driverId: _, ...old } = ADAPTER;
    const probed = ["1111111111111111", "2222222222222222"];
    let reprobes = 0;
    let cached: unknown = REPORT(old);
    const f = fakes();
    const svc = makeFramesService({
      ...f.deps,
      capabilities: () => Effect.succeed(structuredClone(cached)),
      reprobe: () => Effect.succeed(REPORT({ ...ADAPTER, driverId: probed[reprobes++] })),
    });
    await run(svc.request(OWNER, REQ));
    // Another GPU, with a driver: the cache's own identity, not the kept probe's.
    cached = REPORT({ ...ADAPTER, name: "another adapter", driverId: "fedcba9876543210" });
    await run(svc.request(OWNER, REQ));
    // Another GPU without a driver: probed again, and that probe's identity keys.
    cached = REPORT({ ...old, name: "a third adapter" });
    await run(svc.request(OWNER, REQ));
    await run(svc.request(OWNER, { ...REQ, maxSide: 48 }));
    expect(reprobes).toBe(2);
    expect(f.submitted.map((p) => p.gpu.driverId)).toEqual(["1111111111111111", "fedcba9876543210", "2222222222222222", "2222222222222222"]);
  });

  test("a provisional re-probe is not kept: it serves its request and the next one probes again", async () => {
    const { driverId: _, ...old } = ADAPTER;
    const f = fakes({ report: REPORT(old), reprobed: { ...REPORT(), provisional: true } });
    await run(f.service.request(OWNER, REQ));
    await run(f.service.request(OWNER, REQ));
    expect(f.reprobes()).toBe(2);
    expect(f.submitted.map((p) => p.gpu.driverId)).toEqual(["0123456789abcdef", "0123456789abcdef"]);
  });

  test("concurrent requests share one re-probe", async () => {
    const { driverId: _, ...old } = ADAPTER;
    let reprobes = 0;
    const f = fakes({ report: REPORT(old) });
    const three = gate(3, REPORT(old));
    const svc = makeFramesService({
      ...f.deps,
      capabilities: three.capabilities,
      reprobe: () =>
        Effect.promise(async () => {
          reprobes++;
          await three.in;
          return REPORT();
        }),
    });
    await Promise.all([run(svc.request(OWNER, REQ)), run(svc.request(OWNER, { ...REQ, maxSide: 48 })), run(svc.request(OWNER, { ...REQ, maxSide: 32 }))]);
    expect(reprobes).toBe(1);
    expect(f.submitted).toHaveLength(3);
    // A failed shared probe fails each waiter and is not kept.
    let n = 0;
    const g = fakes({ report: REPORT(old) });
    const two = gate(2, REPORT(old));
    const failing = makeFramesService({
      ...g.deps,
      capabilities: two.capabilities,
      reprobe: () => Effect.promise(() => two.in).pipe(Effect.andThen(() => (++n === 1 ? Effect.fail(finError("WAIT_TIMEOUT", "still running", { job: "c1" })) : Effect.succeed(REPORT())))),
    });
    const both = await Promise.all([fail(failing.request(OWNER, REQ)), fail(failing.request(OWNER, { ...REQ, maxSide: 48 }))]);
    expect(both.map((e) => e.code)).toEqual(["WAIT_TIMEOUT", "WAIT_TIMEOUT"]);
    await run(failing.request(OWNER, REQ));
    expect(n).toBe(2);
  });

  test("a re-probe is shared only within its owner: another owner's refusal never reaches it", async () => {
    const { driverId: _, ...old } = ADAPTER;
    const owners: string[] = [];
    const f = fakes({ report: REPORT(old) });
    const both = gate(2, REPORT(old));
    const svc = makeFramesService({
      ...f.deps,
      capabilities: both.capabilities,
      reprobe: (owner) =>
        Effect.promise(() => both.in).pipe(
          Effect.andThen(() => {
            owners.push(`${owner.kind}:${owner.id}`);
            return owner.kind === "agent" ? Effect.fail(finError("MODE_FORBIDS", "plan mode", { mode: "plan" })) : Effect.succeed(REPORT());
          }),
        ),
    });
    const agent = { kind: "agent", id: "s1" } as const;
    const [a, b] = await Promise.all([fail(svc.request(agent, REQ)), run(svc.request(OWNER, { ...REQ, maxSide: 48 }))]);
    expect(a).toMatchObject({ code: "MODE_FORBIDS" });
    expect(b).toBeDefined();
    expect(owners.sort()).toEqual(["agent:s1", "local:local"]);
  });

  test("a failed re-probe is not kept: the next request probes again", async () => {
    const { driverId: _, ...old } = ADAPTER;
    let n = 0;
    const f = fakes({ report: REPORT(old) });
    const deps = { ...f.deps, reprobe: () => (++n === 1 ? Effect.fail(finError("WAIT_TIMEOUT", "still running", { job: "c1" })) : Effect.succeed(REPORT())) };
    const service = makeFramesService(deps);
    expect(await fail(service.request(OWNER, REQ))).toMatchObject({ code: "WAIT_TIMEOUT" });
    await run(service.request(OWNER, REQ));
    expect(n).toBe(2);
  });

  test("no GPU refuses with GPU_UNAVAILABLE", async () => {
    const f = fakes({ report: { codecs: REPORT().codecs } });
    expect(await fail(f.service.request(OWNER, REQ))).toMatchObject({ code: "GPU_UNAVAILABLE", details: { reason: "noAdapter" } });
    expect(f.submitted).toHaveLength(0);
  });

  test("an adapter without driver strings is named by its backend, name and OS build", () => {
    // wgpu's Metal backend: no PCI ids, `driver_id("", "")` (review B1).
    const mac = { ...ADAPTER, backend: "metal", name: "Apple M2", vendor: 0, device: 0, software: false, driverId: "2d3adedff11b61f1" };
    const a = mediaFeedGpu(mac)!;
    const b = mediaFeedGpu({ ...mac, name: "Apple M3" })!;
    expect(a.driverId).not.toBe(mac.driverId);
    expect(a.driverId).not.toBe(b.driverId);
  });
});

/** A feed entry `checkFeedEntry` accepts for `plan`, made on `gpu`, in `dir`. */
function writeFeedEntry(dir: string, plan: FramesPlan, gpu: FeedGpu) {
  mkdirSync(dir, { recursive: true });
  const frameBytes = plan.width * plan.height * (plan.format === "rgb8" ? 3 : 1);
  const meta = { version: 1, width: plan.width, height: plan.height, format: plan.format, colour: { primaries: "bt709", transfer: "srgb", range: "full" }, frames: plan.frames, chunkFrames: plan.frames, outOfRange: 0, rotationApplied: 0, decoder: { backend: "dav1d", class: "software" }, gpu };
  const index = Buffer.alloc(16 + 22 * plan.frames);
  index.write("FINFRIX\0", 0, "latin1");
  index.writeUInt32LE(1, 8);
  index.writeUInt32LE(plan.frames, 12);
  for (let i = 0; i < plan.frames; i++) {
    const at = 16 + 22 * i;
    index.writeUInt32LE(i, at);
    index.writeBigInt64LE(BigInt(i), at + 4);
    index.writeUInt32LE(30, at + 12);
    index.writeUInt16LE(0, at + 16);
    index.writeUInt32LE(i * frameBytes, at + 18);
  }
  writeFileSync(join(dir, "feed.json"), JSON.stringify(meta));
  writeFileSync(join(dir, "index.bin"), index);
  writeFileSync(join(dir, "frames-0.bin"), Buffer.alloc(plan.frames * frameBytes));
}

// Decision 17, design 2026-11-20: the service remembers the worker's own GPU identity, whoever
// waited for the job that named it, and keys with it while the report names the same GPU.
describe("the worker's GPU identity", () => {
  const REPORTED = mediaFeedGpu(ADAPTER)!;
  const A1: FeedGpu = { backend: "vulkan", name: "AMD Radeon RX 9070 XT", vendor: 0x1002, device: 0x7550, software: false, driverId: "00112233445566aa" };
  const A2: FeedGpu = { ...A1, name: "NVIDIA RTX 5080", vendor: 0x10de, device: 0x2c02, driverId: "00112233445566bb" };
  const changed = (actual: unknown): Partial<JobView> => ({ state: "failed", error: { code: "GPU_UNAVAILABLE", message: "another GPU", details: { reason: "adapterChanged", actual } } });
  const ended = (id: string, view: Partial<JobView>): JobView => ({ id, kind: MEDIA_FRAMES, ...view }) as JobView;
  /** A first request that is left `making` (job `j1`), whose job then ends `adapterChanged` with `actual`. */
  const learned = async (f: ReturnType<typeof fakes>, actual: unknown) => {
    const first = await run(f.service.request(OWNER, { ...REQ, wait: false }));
    expect(first).toEqual({ key: planFor(REPORTED).key, state: "making", job: "j1" });
    f.service.jobEnded(ended("j1", changed(actual)));
  };
  const queuedFirst = (params: FramesParams, n: number): Partial<JobView> => (n === 1 ? { state: "queued" } : {});

  for (const wait of [false, true]) {
    test(`a caller that did not wait asks again and gets a feed keyed with the worker's GPU (wait: ${wait})`, async () => {
      const f = fakes({ answer: queuedFirst });
      await learned(f, A1);
      const again = await run(f.service.request(OWNER, { ...REQ, wait }));
      expect(f.submitted).toHaveLength(2);
      expect(f.submitted[1]!.gpu).toEqual(A1);
      expect(f.submitted[1]!.key).toBe(planFor(A1).key);
      expect(again).toMatchObject({ key: planFor(A1).key, state: "ready", job: "j2" });
    });
  }

  test("a wait that timed out: the job's later adapterChanged keys the next request", async () => {
    const f = fakes({ answer: (_, n) => (n === 1 ? { state: "running" } : {}), wait: (id) => (id === "j1" ? "timeout" : {}) });
    expect(await fail(f.service.request(OWNER, REQ))).toMatchObject({ code: "WAIT_TIMEOUT", details: { job: "j1" } });
    f.service.jobEnded(ended("j1", changed(A1)));
    await run(f.service.request(OWNER, REQ));
    expect(f.submitted.map((p) => p.gpu)).toEqual([REPORTED, A1]);
  });

  test("a cache hit under the learned key answers at once", async () => {
    const hits = new Set<string>();
    const f = fakes({ answer: queuedFirst, hits });
    await learned(f, A1);
    writeFeedEntry(join(f.dir, "entry"), planFor(A1), A1);
    hits.add(planFor(A1).key);
    const a = await run(f.service.request(OWNER, REQ));
    expect(a).toMatchObject({ key: planFor(A1).key, state: "ready", cached: true, result: { gpu: A1 } });
    expect(f.submitted).toHaveLength(1);
  });

  test("a second mismatch from the learned identity fails after two jobs; the newer one is kept", async () => {
    const f = fakes({ answer: (_, n) => (n === 1 ? { state: "queued" } : n <= 3 ? changed(A2) : {}) });
    await learned(f, A1);
    expect(await fail(f.service.request(OWNER, REQ))).toMatchObject({ code: "GPU_UNAVAILABLE", details: { reason: "adapterChanged" } });
    expect(f.submitted.slice(1).map((p) => p.gpu)).toEqual([A1, A2]);
    await run(f.service.request(OWNER, REQ));
    expect(f.submitted).toHaveLength(4);
    expect(f.submitted[3]!.gpu).toEqual(A2);
  });

  test("another GPU in the report sets the learned identity aside", async () => {
    const f = fakes({ answer: queuedFirst });
    await learned(f, A1);
    const other = { ...ADAPTER, driverId: "fedcba9876543210" };
    f.setReport(REPORT(other));
    await run(f.service.request(OWNER, REQ));
    expect(f.submitted[1]!.gpu).toEqual(mediaFeedGpu(other));
  });

  test("other kinds, other errors, other outcomes and other jobs teach nothing", async () => {
    const cases: ReadonlyArray<JobView> = [
      { ...ended("j1", changed(A1)), kind: "media.proxy" },
      ended("j1", { state: "failed", error: { code: "GPU_UNAVAILABLE", message: "gone", details: { reason: "deviceRemoved", actual: A1 } } }),
      ended("j1", { state: "failed", error: { code: "DECODE_FAILED", message: "bad", details: { reason: "adapterChanged", actual: A1 } } }),
      ended("j1", { ...changed(A1), state: "cancelled" }),
      // A job this service did not submit (another run's, or another caller's).
      ended("j9", changed(A1)),
    ];
    for (const job of cases) {
      const f = fakes({ answer: queuedFirst });
      await run(f.service.request(OWNER, { ...REQ, wait: false }));
      f.service.jobEnded(job);
      await run(f.service.request(OWNER, REQ));
      expect(f.submitted.map((p) => p.gpu)).toEqual([REPORTED, REPORTED]);
    }
  });

  test("a request the plan refuses for any GPU keeps the learned identity", async () => {
    const f = fakes({ answer: queuedFirst });
    await learned(f, A1);
    expect((await fail(f.service.request(OWNER, { ...REQ, maxSide: 1 }))).code).not.toBe("GPU_UNAVAILABLE");
    await run(f.service.request(OWNER, REQ));
    expect(f.submitted.map((p) => p.gpu)).toEqual([REPORTED, A1]);
  });

  test("an older job's late mismatch does not replace what a newer one taught", async () => {
    const f = fakes({ answer: (_, n) => (n <= 2 ? { state: "queued" } : {}) });
    await run(f.service.request(OWNER, { ...REQ, wait: false })); // j1, keyed under the first report
    const other = { ...ADAPTER, driverId: "fedcba9876543210" };
    f.setReport(REPORT(other));
    await run(f.service.request(OWNER, { ...REQ, wait: false })); // j2, under the newer report
    f.service.jobEnded(ended("j2", changed(A1)));
    f.service.jobEnded(ended("j1", changed(A1))); // late, and under the older report
    await run(f.service.request(OWNER, REQ));
    expect(f.submitted.map((p) => p.gpu)).toEqual([REPORTED, mediaFeedGpu(other), A1]);
  });

  test("a request under an older report teaches that report only", async () => {
    const f = fakes({ answer: (_, n) => (n <= 2 ? { state: "queued" } : {}) });
    const other = { ...ADAPTER, driverId: "fedcba9876543210" };
    f.setReport(REPORT(other));
    await run(f.service.request(OWNER, { ...REQ, wait: false })); // j1, under the newer report
    f.service.jobEnded(ended("j1", changed(A1)));
    f.setReport(REPORT()); // a request that read the older report, finishing later
    await run(f.service.request(OWNER, { ...REQ, wait: false })); // j2
    f.service.jobEnded(ended("j2", changed(A2)));
    f.setReport(REPORT(other));
    await run(f.service.request(OWNER, REQ));
    expect(f.submitted.map((p) => p.gpu)).toEqual([mediaFeedGpu(other), REPORTED, A1]);
  });

  test("the latest observation under a report wins, whichever job was submitted first", async () => {
    const f = fakes({ answer: (_, n) => (n <= 2 ? { state: "queued" } : {}) });
    await run(f.service.request(OWNER, { ...REQ, wait: false })); // j1
    await run(f.service.request(OWNER, { ...REQ, wait: false, maxSide: 48 })); // j2, another key
    f.service.jobEnded(ended("j2", changed(A1)));
    f.service.jobEnded(ended("j1", changed(A2))); // resumed after the GPU changed again
    await run(f.service.request(OWNER, REQ));
    expect(f.submitted[2]!.gpu).toEqual(A2);
  });

  test("an actual with fields a FeedGpu lacks is kept and retried with as its six fields", async () => {
    const extra = { ...A1, driverMajor: 5 };
    const f = fakes({ answer: queuedFirst });
    await learned(f, extra);
    await run(f.service.request(OWNER, REQ));
    expect(f.submitted[1]!.gpu).toEqual(A1);
    const g = fakes({ answer: (_, n) => (n === 1 ? changed(extra) : {}) });
    expect(await run(g.service.request(OWNER, REQ))).toMatchObject({ key: planFor(A1).key, state: "ready" });
    expect(g.submitted[1]!.gpu).toEqual(A1);
  });

  for (const bad of [{ ...A1, vendor: -1 }, { ...A1, backend: "" }, { ...A1, backend: "v".repeat(33) }, { ...A1, name: "é".repeat(129) }]) test(`an actual the planner refuses is neither kept nor retried with (${JSON.stringify(bad).slice(0, 40)})`, async () => {
    const f = fakes({ answer: queuedFirst });
    await learned(f, bad);
    await run(f.service.request(OWNER, REQ));
    expect(f.submitted.map((p) => p.gpu)).toEqual([REPORTED, REPORTED]);
    // A waiting request whose job names it fails with the worker's refusal, after one job.
    const g = fakes({ answer: () => changed(bad) });
    expect(await fail(g.service.request(OWNER, REQ))).toMatchObject({ code: "GPU_UNAVAILABLE", details: { reason: "adapterChanged" } });
    expect(g.submitted).toHaveLength(1);
  });

  test("a malformed actual is not kept", async () => {
    const f = fakes({ answer: queuedFirst });
    await learned(f, { backend: "vulkan", name: 7 });
    await run(f.service.request(OWNER, REQ));
    expect(f.submitted.map((p) => p.gpu)).toEqual([REPORTED, REPORTED]);
  });
});

describe("reach and the entry", () => {
  test("reach: another project's asset is NOT_FOUND", async () => {
    const f = fakes();
    // `b1` is a real video asset of `p2`: asked through `p1`, it is not found, and nothing runs.
    expect((await fail(f.service.request(OWNER, { ...REQ, asset: "b1" }))).code).toBe("ASSET_NOT_FOUND");
    expect(f.submitted).toHaveLength(0);
    await run(f.service.request(OWNER, { ...REQ, projectId: "p2", asset: "b1" }));
    expect(f.submitted.map((p) => [p.projectId, p.source.asset])).toEqual([["p2", "b1"]]);
    expect((await fail(f.service.request(OWNER, { ...REQ, projectId: "p3" }))).code).toBe("PROJECT_NOT_FOUND");
  });

  test("an offline original is ORIGINALS_MISSING, its path not named", async () => {
    const f = fakes();
    rmSync(join(f.deps.registry.dirOf("p1")!, "clip.mp4"));
    const e = await fail(f.service.request(OWNER, REQ));
    expect(e).toMatchObject({ code: "ORIGINALS_MISSING", details: { asset: "a1" } });
    expect(JSON.stringify(e)).not.toContain(work);
  });

  test("meta and files are checked at commit", async () => {
    const gpu = mediaFeedGpu(ADAPTER)!;
    const plan = planFor(gpu);
    const p: FramesParams = { source: { fingerprint: "fp", asset: "a1" }, sample: STRIDE, maxSide: plan.maxSide, format: "gray8", gpu, decoderClass: plan.decoderClass, display: { width: 160, height: 90 }, frames: 12, chunks: 1, key: plan.key };
    const dir = mkdtempSync(join(work, "entry-"));
    const w = plan.width;
    const h = plan.height;
    const meta = { version: 1, width: w, height: h, format: "gray8", colour: { primaries: "bt709", transfer: "srgb", range: "full" }, frames: 12, chunkFrames: 12, outOfRange: 0, rotationApplied: 0, decoder: { backend: "dav1d", class: "software" }, gpu };
    const index = (offsets: (i: number) => number) => {
      const b = Buffer.alloc(16 + 22 * 12);
      b.write("FINFRIX\0", 0, "latin1");
      b.writeUInt32LE(1, 8);
      b.writeUInt32LE(12, 12);
      for (let i = 0; i < 12; i++) {
        const at = 16 + 22 * i;
        b.writeUInt32LE(i, at);
        b.writeBigInt64LE(BigInt(i), at + 4);
        b.writeUInt32LE(30, at + 12);
        b.writeUInt16LE(0, at + 16);
        b.writeUInt32LE(offsets(i), at + 18);
      }
      return b;
    };
    const write = (m: object, idx: Buffer, chunkBytes: number) => {
      writeFileSync(join(dir, "feed.json"), JSON.stringify(m));
      writeFileSync(join(dir, "index.bin"), idx);
      writeFileSync(join(dir, "frames-0.bin"), Buffer.alloc(chunkBytes));
    };
    write(meta, index((i) => i * w * h), 12 * w * h);
    expect(await checkFeedEntry(dir, p)).toEqual({ key: plan.key, width: w, height: h, frames: 12, chunks: 1, outOfRange: 0, decoder: meta.decoder, gpu, toneMapped: false });
    expect(decodeFeedIndex(readFileSync(join(dir, "index.bin")))).toHaveLength(12);
    const corrupt = async () => (await checkFeedEntry(dir, p).then(() => null, (e: FinError) => e))?.details;
    // A frame at another offset than the layout's.
    write(meta, index((i) => (i === 5 ? 0 : i * w * h)), 12 * w * h);
    expect(await corrupt()).toEqual({ at: "index.bin" });
    // A chunk short of its frames.
    write(meta, index((i) => i * w * h), 12 * w * h - 1);
    expect(await corrupt()).toEqual({ at: "frames-0.bin" });
    // Made on another GPU, or more frames than planned.
    write({ ...meta, gpu: { ...gpu, driverId: "ffffffffffffffff" } }, index((i) => i * w * h), 12 * w * h);
    expect(await corrupt()).toEqual({ at: "feed.json" });
    write({ ...meta, frames: 13 }, index((i) => i * w * h), 12 * w * h);
    expect(await corrupt()).toEqual({ at: "feed.json" });
    // Another size than the plan's.
    write({ ...meta, width: w - 2 }, index((i) => i * (w - 2) * h), 12 * (w - 2) * h);
    expect(await corrupt()).toEqual({ at: "feed.json" });
    // A feed.json past its cap, or an index.bin longer than the planned frames' records.
    write(meta, index((i) => i * w * h), 12 * w * h);
    writeFileSync(join(dir, "feed.json"), JSON.stringify({ ...meta, pad: "x".repeat(70_000) }));
    expect(await corrupt()).toEqual({ at: "feed.json" });
    writeFileSync(join(dir, "feed.json"), JSON.stringify(meta));
    writeFileSync(join(dir, "index.bin"), Buffer.concat([index((i) => i * w * h), Buffer.alloc(16 + 22 * 12)]));
    expect(await corrupt()).toEqual({ at: "index.bin" });
    // Not an index.
    writeFileSync(join(dir, "index.bin"), "not an index");
    expect(await corrupt()).toEqual({ at: "index.bin" });
    // A rate planned past the video's end (review S1): 4 chunks planned, 1 made, the rest empty.
    write({ ...meta, outOfRange: 18 }, index((i) => i * w * h), 12 * w * h);
    expect(await checkFeedEntry(dir, { ...p, frames: 30, chunks: 4 })).toMatchObject({ frames: 12, chunks: 1, outOfRange: 18 });
  });

  test("a failed or timed-out re-probe is its own error, not driverUnknown", async () => {
    const engine = (view: Partial<JobView> | "timeout") =>
      ({
        submit: () => Effect.succeed({ id: "c1", kind: "media.capabilities", state: "queued" } as JobView),
        wait: () => (view === "timeout" ? Effect.fail(finError("WAIT_TIMEOUT", "still running", { ids: ["c1"] })) : Effect.succeed([{ id: "c1", ...view }] as never)),
      }) as never;
    const failed = await fail(capabilityReprobe(engine({ state: "failed", error: { code: "GPU_UNAVAILABLE", message: "no adapter", details: { reason: "noAdapter" } } }), 1000)(OWNER));
    expect(failed).toMatchObject({ code: "GPU_UNAVAILABLE", details: { reason: "noAdapter", job: "c1" } });
    expect(await fail(capabilityReprobe(engine({ state: "cancelled" }), 1000)(OWNER))).toMatchObject({ code: "JOB_FAILED", details: { job: "c1", state: "cancelled" } });
    expect(await fail(capabilityReprobe(engine("timeout"), 1000)(OWNER))).toMatchObject({ code: "WAIT_TIMEOUT", details: { job: "c1" } });
    expect(await run(capabilityReprobe(engine({ state: "succeeded", result: REPORT() }), 1000)(OWNER))).toEqual(REPORT());
    // Through the service: the probe's own error reaches the caller.
    const f = fakes({ report: REPORT({ ...ADAPTER, driverId: undefined }) });
    const svc = makeFramesService({ ...f.deps, reprobe: capabilityReprobe(engine({ state: "failed", error: { code: "JOB_FAILED", message: "probe crashed", details: {} } }), 1000) });
    expect(await fail(svc.request(OWNER, REQ))).toMatchObject({ code: "JOB_FAILED", details: { job: "c1" } });
  });
});

const tx = (txId: string, baseRev: number, ops: unknown[]) => JSON.stringify({ txId, author: "test", branch: "main", baseRev, schemaVersion: SCHEMA_VERSION, ops });

/** A real engine with the media kinds, the cache and the frames service over one project with asset `a1` on the clip (`asset`: its id as minted, with the device tag). */
async function setup() {
  const serverData = realpathSync(mkdtempSync(join(work, "sd-")));
  const dir = join(mkdtempSync(join(work, "proj-")), "p");
  mkdirSync(dir, { recursive: true });
  const engine = await Engine.create(serverData, dir, "Frames", "30");
  engines.push(engine);
  const a1 = inProject(dir, media);
  const added = JSON.parse(await engine.commit(tx("t1", 0, [{ op: "asset.add", id: "$a1", location: projectLocation(a1), duration: "2/5", video: { width: 160, height: 90, rate: "30" }, fingerprint: fakeFp2("a1") }]))) as { bindings: Record<string, string> };
  const asset = added.bindings["$a1"]!;
  const cache = await openCache(serverData);
  let caps: ReturnType<typeof mediaCapabilities> | undefined;
  const projects = {
    onBranch: <A>(projectId: string, branch: string, f: (e: Engine, b: string, roots: string) => Promise<string>) =>
      projectId !== engine.projectId ? Effect.fail(toFinError(new Error("unknown project"))) : Effect.tryPromise({ try: async () => JSON.parse(await f(engine, branch, JSON.stringify(testRoots(dir)))) as A, catch: toFinError }),
    prepareMediaJob: () => Effect.die("unused"),
    dirOf: (projectId: string) => (projectId === engine.projectId ? dir : undefined),
  };
  const t = await testEngine({ serverData, register: (r) => registerMediaKinds(r, { serverData, projects, proxy: { cache: () => cache, report: () => caps?.current() } }) });
  caps = mediaCapabilities({ engine: t.engine });
  const registry = {
    ensure: () => Effect.void,
    resolveBranch: (_: string, b: string) => Effect.succeed(b),
    snapshot: (_: string, b: string) => Effect.tryPromise({ try: async () => JSON.parse(await engine.snapshot(b)) as { rev: number; project: unknown; generation: { incarnation: string; n: number } }, catch: toFinError }),
    dirOf: projects.dirOf,
  };
  const frames = makeFramesService({ registry, engine: t.engine, capabilities: caps, reprobe: caps, cache: () => cache });
  return { t, cache, frames, caps, pid: engine.projectId, asset };
}

/** Whether a failure is the GPU's absence (the test then stops, unless the GPU is required). */
function noGpu(e: { code: string } | null | undefined): boolean {
  if (e?.code !== "GPU_UNAVAILABLE") return false;
  if (GPU_REQUIRED) throw new Error("FIN_REQUIRE_GPU=1 but the worker has no GPU adapter");
  console.warn("media.frames: no GPU adapter here; set FIN_REQUIRE_GPU=1 to fail instead");
  return true;
}

describe("the job and the RPC", () => {
  test("cache hit answers without a job", async () => {
    const { cache, frames, pid, asset } = await setup();
    const made = await Effect.runPromise(Effect.result(frames.request(OWNER, { projectId: pid, asset, sample: { rate: { fps: "10" } }, maxSide: 64 })));
    if (made._tag === "Failure" && noGpu(made.failure)) return;
    if (made._tag === "Failure") throw made.failure;
    const a = made.success;
    expect(a).toMatchObject({ state: "ready", result: { width: 64, height: 36, chunks: 1, decoder: { backend: expect.any(String) } } });
    expect(a.job).toBeDefined();
    const meta = (await cache.lookup(a.key)) as EntryMeta;
    expect(meta).toMatchObject({ recipe: "frames", fingerprint: fakeFp2("a1") });
    expect(meta.files.map((f) => f.name).sort()).toEqual(["feed.json", "frames-0.bin", "index.bin"]);
    expect(await cache.projectsOf(a.key)).toEqual([pid]);
    // Asked again: from the cache, no job.
    const again = await run(frames.request(OWNER, { projectId: pid, asset, sample: { rate: { fps: "10" } }, maxSide: 64 }));
    expect(again).toEqual({ key: a.key, state: "ready", cached: true, result: a.result });
  }, 300_000);

  test("dedupe by key joins a running job", async () => {
    const { t, frames, caps, pid, asset } = await setup();
    const req = { projectId: pid, asset, sample: { stride: { everyFrames: 2 } }, maxSide: 32, wait: false } as const;
    // The capability answer first (its probe is a job too); then the engine holds every job, so
    // the first feed job cannot finish before the second ask.
    const report = await Effect.runPromise(Effect.result(caps(OWNER)));
    if (report._tag === "Failure" && noGpu(report.failure)) return;
    await run(t.engine.pause({ all: true }));
    // A report without an adapter answers, and the request refuses: no GPU here either.
    const asked = await Effect.runPromise(Effect.result(frames.request(OWNER, req)));
    if (asked._tag === "Failure" && noGpu(asked.failure)) return;
    if (asked._tag === "Failure") throw asked.failure;
    const first = asked.success;
    expect(first).toMatchObject({ state: "making", job: expect.any(String) });
    const second = await run(frames.request(OWNER, req));
    expect(second).toEqual(first);
    await run(t.engine.resume({ all: true }));
    const [done] = await run(t.engine.wait([first.job!], { timeoutMs: 240_000 }));
    if (noGpu((done as JobView).error)) return;
    expect((done as JobView).state).toBe("succeeded");
  }, 300_000);
});

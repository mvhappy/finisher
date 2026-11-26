// `media.thumbs` (6B-1 plan Task 15, Decision 17): the kind, its params and plan, and the job
// through the real worker and cache: thumbnails and a filmstrip made, committed and served, the
// `1080` proxy listed in the job's manifest and pinned for the job when its entry exists, the
// cache answering with the original offline, items restricted for a retry, and the refusals. The GPU scale pass runs on SwiftShader here (`FIN_GPU=software`); a host without any
// adapter skips (`FIN_REQUIRE_GPU=1` fails instead).
import { copyFileSync, mkdtempSync, readFileSync, realpathSync, renameSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError } from "@finisher/contracts";
import { type EntryMeta, type RenderManifest, type StripIndex, type ThumbsMode, type ThumbsParams, SCHEMA_VERSION } from "@finisher/core-types";
import { Engine, mediaThumbsPlan, validateJobParams } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterAll, afterEach, beforeAll, describe, expect, test, vi } from "vitest";
import { toFinError } from "../src/errors.ts";
import { registerMediaKinds } from "../src/jobs/kinds/media.register.ts";
import { decodersOf, proxyCodec } from "../src/jobs/kinds/media.proxy.ts";
import { MEDIA_THUMBS, mediaThumbsKind, thumbsDedupe, thumbsItems } from "../src/jobs/kinds/media.thumbs.ts";
import { mediaCapabilities } from "../src/media/caps.ts";
import { BATCH_MEMORY, BATCH_MEMORY_LARGE } from "../src/media/memory.ts";
import { makeProxyService } from "../src/media/proxy.ts";
import type { MediaCacheService } from "../src/media/cache.ts";
import { MAX_THUMB_SIDE, MAX_TILE_HEIGHT, MIN_THUMB_SIDE, MIN_TILE_HEIGHT, makeThumbsService } from "../src/media/thumbs.ts";
import { mediaWiring } from "../src/media/wiring.ts";
import { jobDirs } from "../src/jobs/files.ts";
import type { KindRegistry, KindSpec, PrepareCtx } from "../src/jobs/kinds.ts";
import { closeTestEngines, testEngine, until } from "./support/jobs.ts";
import { fakeFp2, inProject, makeAv1Fixture, projectLocation, testRoots } from "./support/media.ts";
import { closeCaches, openCache } from "./support/media-caches.ts";

const GPU_REQUIRED = process.env.FIN_REQUIRE_GPU === "1";
const OWNER = { kind: "local", id: "local" } as const;

let work: string;
let media: string;
const engines: Engine[] = [];

beforeAll(() => {
  process.env.FIN_GPU ??= "software";
  work = realpathSync(mkdtempSync(join(tmpdir(), "fin-thumbs-")));
  media = join(work, "clip.mp4");
  makeAv1Fixture(media, 12);
}, 600_000);

afterEach(async () => {
  await closeTestEngines();
  for (const e of engines.splice(0)) await e.close();
  await closeCaches();
});

afterAll(() => rmSync(work, { recursive: true, force: true }));

const planOf = (fp: string, mode: ThumbsMode, duration?: string) =>
  mediaThumbsPlan({ fingerprint: fp, mode, sourceCodec: "av1", decoders: ["dav1d"], ...(duration === undefined ? {} : { duration }) });

/** `planOf` as the live report plans it (the worker's own decoders, 6B-1 Task 8). */
const livePlan = (report: unknown, fp: string, mode: ThumbsMode) => mediaThumbsPlan({ fingerprint: fp, mode, sourceCodec: "av1", decoders: decodersOf(report, "av1") });

/** The AV1 decoder the live report names first, and whether it decodes in hardware. */
function av1Decoder(report: unknown): { name: string; hw: boolean } {
  const row = (report as { codecs?: Array<{ codec: string; bitDepth?: number; backends: Array<{ name: string; direction: string; hw: boolean }> }> }).codecs?.find((c) => c.codec === "av1" && c.bitDepth === 8);
  const d = row?.backends.find((b) => b.direction === "decode");
  return { name: d?.name ?? "dav1d", hw: d?.hw ?? false };
}

const THUMBS_MODE: ThumbsMode = { thumbs: { times: ["0", "1/10", "1/5"], maxSide: 128 } };

function params(over: Record<string, unknown> = {}): ThumbsParams {
  const planned = planOf(fakeFp2("a1"), THUMBS_MODE);
  const p = { fingerprint: fakeFp2("a1"), asset: "a1", mode: planned.mode, decoderClass: planned.decoderClass, key: planned.key, ...over } as Record<string, unknown>;
  for (const k of Object.keys(p)) if (p[k] === undefined) delete p[k];
  return p as unknown as ThumbsParams;
}

describe("the kind", () => {
  const kind = () => mediaThumbsKind({ serverData: "/sd", projects: { onBranch: () => Effect.die(0) }, cache: () => undefined });

  test("background, cold, gpu, items per thumbnail or sprite, identity by the cache key, poison remembered", () => {
    const k = kind();
    expect(k).toMatchObject({ kind: MEDIA_THUMBS, version: 1, family: "media", warm: false, defaultPriority: "background", qos: "background", rememberPoison: true });
    expect((k.resources as () => unknown)()).toEqual(["gpu"]);
    expect(k.batch!.items(params())).toEqual(["0", "1", "2"]);
    expect(thumbsItems(params())).toEqual(["0", "1", "2"]);
    const strip = planOf(fakeFp2("a1"), { strip: { tileHeight: 90 } }, "25");
    expect(strip.mode).toEqual({ strip: { tileHeight: 90, sprites: 3 } });
    expect(strip.items).toEqual(["0", "1", "2"]);
    expect(k.batch!.items(params({ mode: strip.mode, key: strip.key }))).toEqual(["0", "1", "2"]);
    // A retry restricts the params to the items not acknowledged: the worker makes those only.
    expect(k.batch!.restrict(params(), ["1", "2"])).toEqual({ ...params(), only: ["1", "2"] });
    expect(k.dedupe!(params())).toBe(thumbsDedupe(params()));
    expect(k.dedupe!(params())).toBe(JSON.stringify([MEDIA_THUMBS, params().key]));
    expect(k.dedupe!(params({ key: planOf(fakeFp2("a1"), { thumbs: { times: ["0"], maxSide: 64 } }).key }))).not.toBe(k.dedupe!(params()));
    const memory = k.memory as (p: ThumbsParams) => unknown;
    expect(memory(params())).toEqual(BATCH_MEMORY);
    expect(memory(params({ display: { width: 3840, height: 2160 } }))).toEqual(BATCH_MEMORY_LARGE);
    const files = k.files as (p: ThumbsParams) => ReadonlyArray<{ name: string }>;
    expect(files(params()).map((f) => f.name)).toEqual(["in/manifest.json", "in/inputs.json", "in/inputs.local.json", "out/"]);
  });

  test("params are fin-media's ThumbsParams: counts, sizes and the key are checked", () => {
    expect(validateJobParams(MEDIA_THUMBS, 1, params())).toMatchObject({ ok: true });
    expect(validateJobParams(MEDIA_THUMBS, 1, params({ key: "x" }))).toMatchObject({ ok: false });
    expect(validateJobParams(MEDIA_THUMBS, 1, params({ mode: { thumbs: { times: [], maxSide: 128 } } }))).toMatchObject({ ok: false });
    expect(validateJobParams(MEDIA_THUMBS, 1, params({ mode: { thumbs: { times: ["0"], maxSide: 4096 } } }))).toMatchObject({ ok: false });
    expect(validateJobParams(MEDIA_THUMBS, 1, params({ only: ["9"] }))).toMatchObject({ ok: false });
    // What a retry submits: the params restricted to the items left.
    expect(validateJobParams(MEDIA_THUMBS, 1, params({ only: ["1", "2"] }))).toMatchObject({ ok: true });
    expect(validateJobParams(MEDIA_THUMBS, 1, { ...params(), path: "/etc/passwd" })).toMatchObject({ ok: false });
  });

  test("the RPC's bounds on maxSide and tileHeight are the params' own (#254)", () => {
    const thumbsAt = (maxSide: number) => {
      const p = planOf("fp-a1", { thumbs: { times: ["0"], maxSide } });
      return validateJobParams(MEDIA_THUMBS, 1, params({ mode: p.mode, key: p.key })).ok;
    };
    const stripAt = (tileHeight: number) => {
      const p = planOf("fp-a1", { strip: { tileHeight } }, "25");
      return validateJobParams(MEDIA_THUMBS, 1, params({ mode: p.mode, key: p.key })).ok;
    };
    expect([MIN_THUMB_SIDE - 1, MIN_THUMB_SIDE, MAX_THUMB_SIDE, MAX_THUMB_SIDE + 1].map(thumbsAt)).toEqual([false, true, true, false]);
    expect([MIN_TILE_HEIGHT - 1, MIN_TILE_HEIGHT, MAX_TILE_HEIGHT, MAX_TILE_HEIGHT + 1].map(stripAt)).toEqual([false, true, true, false]);
  });

  test("the key is planned with the report's decoder and a filmstrip's sprites from the duration", () => {
    expect(planOf("fp", THUMBS_MODE)).toMatchObject({ decoder: "dav1d", decoderClass: "software" });
    expect(planOf("fp", { strip: { tileHeight: 90 } }, "101/10").mode).toEqual({ strip: { tileHeight: 90, sprites: 2 } });
    const other = planOf("fp", { thumbs: { times: ["0", "1/10", "1/5"], maxSide: 64 } });
    expect(other.key).not.toBe(planOf("fp", THUMBS_MODE).key);
    let err: unknown;
    try {
      mediaThumbsPlan({ fingerprint: "fp", mode: THUMBS_MODE, sourceCodec: "h264", decoders: ["dav1d"] });
    } catch (e) {
      err = e;
    }
    expect(err).toMatchObject({ code: "CODEC_UNAVAILABLE", details: { direction: "decode" } });
    // A filmstrip with no duration cannot be planned.
    err = undefined;
    try {
      planOf("fp", { strip: { tileHeight: 90 } });
    } catch (e) {
      err = e;
    }
    expect(err).toMatchObject({ code: "INVALID_REQUEST" });
  });
});

const tx = (txId: string, baseRev: number, ops: unknown[]) => JSON.stringify({ txId, author: "test", branch: "main", baseRev, schemaVersion: SCHEMA_VERSION, ops });

/**
 * A project with asset `a1` (fingerprint `fp`) on a copy of the clip at `clip` inside the project
 * folder, and `a2` audio-only: relative originals, granted whatever their made-up fingerprints.
 */
async function project(serverData: string, fp: string, clip = media): Promise<{ engine: Engine; dir: string; original: string; ids: { a1: string; a2: string } }> {
  const dir = join(mkdtempSync(join(work, "proj-")), "p");
  const engine = await Engine.create(serverData, dir, "Thumbs", "30");
  engines.push(engine);
  const a1 = inProject(dir, clip);
  const { bindings } = JSON.parse(
    await engine.commit(
      tx("t1", 0, [
        { op: "asset.add", id: "$a1", location: projectLocation(a1), duration: "2/5", video: { width: 160, height: 90, rate: "30" }, fingerprint: fp },
        { op: "asset.add", id: "$a2", location: projectLocation(inProject(dir, join(work, "sound.wav"))), duration: "1", audio: { sampleRate: 48000, channels: 2 }, fingerprint: fakeFp2("sound") },
      ]),
    ),
  ) as { bindings: { $a1: string; $a2: string } };
  return { engine, dir, original: join(dir, a1), ids: { a1: bindings.$a1, a2: bindings.$a2 } };
}

/**
 * `r`, with `media.thumbs`' `prepare` keeping a copy of each job's `in/manifest.json` in
 * `manifests` (by job id): the job's directory is deleted when the job ends, right after its
 * waiters are told (#394), so a test reads the copy.
 */
function keepingManifests(r: KindRegistry, jobsRoot: string, manifests: Map<string, RenderManifest>): KindRegistry {
  return new Proxy(r, {
    get(target, key) {
      if (key !== "registerKind") {
        const v = Reflect.get(target, key) as unknown;
        return typeof v === "function" ? v.bind(target) : v;
      }
      return <P, R>(k: KindSpec<P, R>) => {
        const prepare = k.prepare;
        if (k.kind !== MEDIA_THUMBS || prepare === undefined) return target.registerKind(k);
        const keep = (ctx: PrepareCtx<P>) => Effect.sync(() => manifests.set(ctx.job.id, JSON.parse(readFileSync(join(jobDirs(jobsRoot, ctx.job.id).job, "in", "manifest.json"), "utf8")) as RenderManifest));
        return target.registerKind({ ...k, prepare: (ctx: PrepareCtx<P>) => Effect.tap(prepare(ctx), () => keep(ctx)) });
      };
    },
  });
}

/**
 * A real engine with the media kinds, the cache and the proxy and thumbs services over one project
 * (its clip `clip`). With `keepManifests`, each thumbnails job's manifest is kept in `manifests`.
 */
async function setup(fp = fakeFp2("a1"), clip = media, { keepManifests = false, ...engineOpts }: { diagnostics?: () => boolean; keepManifests?: boolean } = {}) {
  const serverData = realpathSync(mkdtempSync(join(work, "sd-")));
  const manifests = new Map<string, RenderManifest>();
  const { engine, dir, original, ids } = await project(serverData, fp, clip);
  const cache = await openCache(serverData);
  let caps: ReturnType<typeof mediaCapabilities> | undefined;
  const projects = {
    onBranch: <A>(projectId: string, branch: string, f: (e: Engine, b: string, roots: string) => Promise<string>) =>
      projectId !== engine.projectId ? Effect.fail(toFinError(new Error("unknown project"))) : Effect.tryPromise({ try: async () => JSON.parse(await f(engine, branch, JSON.stringify(testRoots(dir)))) as A, catch: toFinError }),
    prepareMediaJob: () => Effect.die("unused"),
    dirOf: (projectId: string) => (projectId === engine.projectId ? dir : undefined),
  };
  const t = await testEngine({
    serverData,
    register: (r) => registerMediaKinds(keepManifests ? keepingManifests(r, join(serverData, "jobs"), manifests) : r, { serverData, projects, proxy: { cache: () => cache, report: () => caps?.current() } }),
    ...engineOpts,
  });
  caps = mediaCapabilities({ engine: t.engine });
  const registry = {
    ensure: () => Effect.void,
    resolveBranch: (_: string, b: string) => Effect.succeed(b),
    snapshot: (_: string, b: string) => Effect.tryPromise({ try: async () => JSON.parse(await engine.snapshot(b)) as { rev: number; project: unknown; generation: { incarnation: string; n: number } }, catch: toFinError }),
    dirOf: projects.dirOf,
  };
  const services = () => {
    const proxies = makeProxyService({ registry, engine: t.engine, capabilities: caps, cache: () => cache });
    return { proxies, thumbs: makeThumbsService({ engine: t.engine, capabilities: caps, proxies, cache: () => cache }) };
  };
  // The live report, asked once: the plans follow it.
  const report: unknown = await Effect.runPromise(caps(OWNER));
  return { t, cache, engine, registry, services, ...services(), report, serverData, manifests, pid: engine.projectId, original, ids };
}

const run = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(e);
const fail = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(Effect.flip(e));

/** Whether a failure is the GPU's absence (the test then stops, unless the GPU is required). */
function noGpu(e: { code: string } | null | undefined): boolean {
  if (e?.code !== "GPU_UNAVAILABLE") return false;
  if (GPU_REQUIRED) throw new Error("FIN_REQUIRE_GPU=1 but the worker has no GPU adapter");
  console.warn("media.thumbs: no GPU adapter here; set FIN_REQUIRE_GPU=1 to fail instead");
  return true;
}

describe("the job and the RPC", () => {
  test("with diagnostics on, a thumbnails job's job.done carries the media object (6B-1 Task 19)", async () => {
    const { t, thumbs, pid, report, ids } = await setup(fakeFp2("diag"), media, { diagnostics: () => true });
    const made = await Effect.runPromise(Effect.result(thumbs.request(OWNER, { projectId: pid, asset: ids.a1, at: ["0", "1/10"], maxSide: 128 })));
    if (made._tag === "Failure" && noGpu(made.failure)) return;
    if (made._tag === "Failure") throw made.failure;
    const done = await until(() => t.sink.done.find((d) => d.kind === "media.thumbs"));
    const d = av1Decoder(report);
    expect(done.extra?.["media"]).toEqual({ codec: "av1", backend: d.name, hw: d.hw, resolution: "sd", frames: 2, rtFactorMilli: 0, cacheHit: false, copyPath: "copy" });
  }, 240_000);

  test("thumbnails are made, committed and served; the second ask is a cache hit", async () => {
    const { cache, thumbs, pid, report, ids } = await setup();
    const made = await Effect.runPromise(Effect.result(thumbs.request(OWNER, { projectId: pid, asset: ids.a1, at: ["0", "1/10", "1/5"], maxSide: 128 })));
    if (made._tag === "Failure" && noGpu(made.failure)) return;
    if (made._tag === "Failure") throw made.failure;
    const a = made.success;
    const planned = livePlan(report, fakeFp2("a1"), THUMBS_MODE);
    expect(a).toMatchObject({ asset: ids.a1, mode: "thumbs", state: "ready", key: planned.key });
    expect(a.result?.files.map((f) => f.name)).toEqual(["t0.png", "t1.png", "t2.png"]);
    const meta = (await cache.lookup(a.key)) as EntryMeta;
    expect(meta).toMatchObject({ recipe: "thumbs", fingerprint: fakeFp2("a1"), decoderClass: planned.decoderClass });
    expect(meta.files.map((f) => f.name)).toEqual(["t0.png", "t1.png", "t2.png"]);
    expect(await cache.projectsOf(a.key)).toEqual([pid]);
    // A PNG at 128 px longest side (the clip is 160 × 90).
    const png = readFileSync(join(cache.entryDir(a.key)!, "t0.png"));
    expect(png.subarray(1, 4).toString()).toBe("PNG");
    expect([png.readUInt32BE(16), png.readUInt32BE(20)]).toEqual([128, 72]);
    // Asked again: answered from the cache, no job.
    const again = await run(thumbs.request(OWNER, { projectId: pid, asset: ids.a1, at: ["0", "1/10", "1/5"], maxSide: 128 }));
    expect(again).toEqual({ asset: ids.a1, mode: "thumbs", key: a.key, state: "ready", cached: true, job: null, result: a.result });
    // Other times are another entry.
    const other = await run(thumbs.request(OWNER, { projectId: pid, asset: ids.a1, at: ["0"], maxSide: 64, wait: false }));
    expect(other.key).not.toBe(a.key);
    expect(other.state).toBe("making");
  }, 240_000);

  test("a filmstrip is made with its index", async () => {
    const { cache, thumbs, pid, ids } = await setup();
    const made = await Effect.runPromise(Effect.result(thumbs.request(OWNER, { projectId: pid, asset: ids.a1, strip: true })));
    if (made._tag === "Failure" && noGpu(made.failure)) return;
    if (made._tag === "Failure") throw made.failure;
    const a = made.success;
    expect(a).toMatchObject({ mode: "strip", state: "ready" });
    expect(a.result?.files.map((f) => f.name)).toEqual(["s0.png", "strip.json"]);
    const index = JSON.parse(readFileSync(join(cache.entryDir(a.key)!, "strip.json"), "utf8")) as StripIndex;
    expect(index).toMatchObject({ version: 1, tileWidth: 160, tileHeight: 90, tileSeconds: 1, spriteSeconds: 10 });
    expect(index.sprites).toEqual([{ file: "s0.png", tiles: [{ at: "0", frame: 0 }] }]);
  }, 240_000);

  test("reads_proxy_when_present: the 1080 proxy is listed in the job's manifest and pinned for the job", async () => {
    const { t, cache, thumbs, proxies, pid, report, manifests, ids } = await setup(fakeFp2("a1"), media, { keepManifests: true });
    const withoutProxy = await Effect.runPromise(Effect.result(thumbs.request(OWNER, { projectId: pid, asset: ids.a1, at: ["0"], maxSide: 64 })));
    if (withoutProxy._tag === "Failure" && noGpu(withoutProxy.failure)) return;
    if (withoutProxy._tag === "Failure") throw withoutProxy.failure;
    const first = await t.engine.get(withoutProxy.success.job!).pipe(Effect.runPromise);
    const firstManifest = manifests.get(first.id)!;
    expect(firstManifest.assets[0]!.proxies ?? []).toEqual([]);
    // Make the 1080 proxy.
    const proxy = await run(proxies.request(OWNER, { projectId: pid, asset: ids.a1, tier: "1080" }));
    expect(proxy.state).toBe("ready");
    // Other thumbnails of the same asset now read it (the worker's tests check the pixels); the
    // answer is the same shape.
    const made = await run(thumbs.request(OWNER, { projectId: pid, asset: ids.a1, at: ["0", "1/10"], maxSide: 64 }));
    expect(made.state).toBe("ready");
    expect(made.result?.files.map((f) => f.name)).toEqual(["t0.png", "t1.png"]);
    const job = await t.engine.get(made.job!).pipe(Effect.runPromise);
    expect(job.params).not.toHaveProperty("proxy");
    const manifest = manifests.get(job.id)!;
    expect(manifest.assets[0]!.proxies).toEqual([expect.objectContaining({ tier: "1080", key: proxy.key, codec: proxyCodec(report) })]);
    // Pinned for the job's life: no wiring here releases it, so the pin is still there.
    expect(await cache.pinsOf(proxy.key)).toContain(`job:${job.id}`);
  }, 300_000);

  test("a thumbnails job's pin on its proxy ends with the job (the wiring's hook)", async () => {
    const s = await setup();
    const proxy = await Effect.runPromise(Effect.result(s.proxies.request(OWNER, { projectId: s.pid, asset: s.ids.a1, tier: "1080" })));
    if (proxy._tag === "Failure" && noGpu(proxy.failure)) return;
    if (proxy._tag === "Failure") throw proxy.failure;
    const key = proxy.success.key;
    const wiring = mediaWiring({ cache: s.cache } as unknown as MediaCacheService, { onDrop: () => {} }, () => {});
    wiring.start(s.t.engine, { registerStage: () => {}, registry: { list: () => [], onRootsChanged: () => () => undefined } } as never, s.registry as never);
    // While the job runs, its manifest's proxy is pinned for it (`prepare`, before the worker starts).
    const held: string[][] = [];
    const watch = setInterval(() => void s.cache.pinsOf(key).then((p) => held.push(p)), 5);
    const made = await run(s.thumbs.request(OWNER, { projectId: s.pid, asset: s.ids.a1, at: ["0", "1/5"], maxSide: 64 }));
    clearInterval(watch);
    expect(held.some((p) => p.includes(`job:${made.job}`))).toBe(true);
    // Released when it ends.
    await vi.waitFor(async () => expect((await s.cache.pinsOf(key)).filter((p) => p.startsWith("job:"))).toEqual([]), { timeout: 10_000 });
  }, 300_000);

  test("the original offline: after a restart the cache answers, and new thumbnails are made from the proxy", async () => {
    // A clip of its own, which goes offline below.
    const clip = join(mkdtempSync(join(work, "offline-")), "clip.mp4");
    copyFileSync(media, clip);
    const s = await setup(fakeFp2("a1"), clip);
    const proxy = await Effect.runPromise(Effect.result(s.proxies.request(OWNER, { projectId: s.pid, asset: s.ids.a1, tier: "1080" })));
    if (proxy._tag === "Failure" && noGpu(proxy.failure)) return;
    if (proxy._tag === "Failure") throw proxy.failure;
    const req = { projectId: s.pid, asset: s.ids.a1, at: ["0", "1/10"], maxSide: 64 };
    const made = await run(s.thumbs.request(OWNER, req));
    expect(made.state).toBe("ready");
    // A restart (services with nothing remembered), the library offline.
    renameSync(s.original, `${s.original}.away`);
    const after = s.services();
    const hit = await run(after.thumbs.request(OWNER, req));
    expect(hit).toEqual({ ...made, cached: true, job: null, result: made.result });
    // Thumbnails never made before: planned from the proxy's meta.json, read from the proxy.
    const fresh = await run(after.thumbs.request(OWNER, { ...req, at: ["1/5"] }));
    expect(fresh.state).toBe("ready");
    const job = await s.t.engine.get(fresh.job!).pipe(Effect.runPromise);
    // Its original is away: only the proxy could have made it.
    expect(job.state).toBe("succeeded");
    expect(job.result).toMatchObject({ items: { "0": { at: "1/5", file: "t0.png" } }, itemErrors: [] });
    // The same key a plan from the original gives (Decision 11).
    expect(fresh.key).toBe(livePlan(s.report, fakeFp2("a1"), { thumbs: { times: ["1/5"], maxSide: 64 } }).key);
    // With no proxy either, the original is needed: its error names no path of this host.
    for (const holder of await s.cache.pinsOf(proxy.success.key)) await s.cache.release(holder);
    await s.cache.gc(0);
    expect(await s.cache.lookup(proxy.success.key)).toBeNull();
    const e = await fail(s.services().thumbs.request(OWNER, { ...req, at: ["1/3"] }));
    expect(JSON.stringify({ message: e.message, details: e.details, fix: e.fix })).not.toContain(s.original);
    expect(e.details).toMatchObject({ asset: s.ids.a1 });
  }, 300_000);

  test("bad requests, an audio asset, an unknown asset and a moved fingerprint are refused", async () => {
    const { t, thumbs, pid, ids } = await setup();
    const bad = async (req: Record<string, unknown>) => (await fail(thumbs.request(OWNER, { projectId: pid, asset: ids.a1, ...req } as never))).code;
    expect(await bad({})).toBe("INVALID_REQUEST");
    expect(await bad({ at: ["0"], strip: true })).toBe("INVALID_REQUEST");
    expect(await bad({ at: [] })).toBe("INVALID_REQUEST");
    expect(await bad({ at: Array.from({ length: 65 }, () => "0") })).toBe("INVALID_REQUEST");
    expect(await bad({ strip: true, maxSide: 64 })).toBe("INVALID_REQUEST");
    expect(await bad({ at: ["0"], tileHeight: 64 })).toBe("INVALID_REQUEST");
    // Out of range is the RPC's refusal too, before any plan or job (#254): INVALID_REQUEST {field}.
    const refusal = (req: Record<string, unknown>) => fail(thumbs.request(OWNER, { projectId: pid, asset: ids.a1, ...req } as never));
    for (const [req, field] of [
      [{ at: ["0"], maxSide: MIN_THUMB_SIDE - 1 }, "maxSide"],
      [{ at: ["0"], maxSide: MAX_THUMB_SIDE + 1 }, "maxSide"],
      [{ at: ["0"], maxSide: 64.5 }, "maxSide"],
      [{ strip: true, tileHeight: MIN_TILE_HEIGHT - 1 }, "tileHeight"],
      [{ strip: true, tileHeight: MAX_TILE_HEIGHT + 1 }, "tileHeight"],
      [{ at: ["0", "-1/5"] }, "at"],
    ] as const) {
      expect(await refusal(req)).toMatchObject({ code: "INVALID_REQUEST", details: { field } });
    }
    // A time spelled otherwise than a canonical rational, before anything is read (an unknown asset too).
    for (const at of [["+1"], ["abc"], ["0", "2/4"], ["1.5"], [1]]) {
      for (const asset of [ids.a1, "a404"]) {
        const e = await refusal({ asset, at });
        expect(e, JSON.stringify(at)).toMatchObject({ code: "INVALID_REQUEST", details: { field: "at" } });
        expect(e.message.startsWith("media.thumbs: at: "), e.message).toBe(true);
        expect(e.fix).toBeTruthy();
      }
    }
    expect(await bad({ asset: ids.a2, at: ["0"] })).toBe("ASSET_TYPE_UNSUPPORTED");
    expect(await bad({ asset: "a404", at: ["0"] })).toBe("ASSET_NOT_FOUND");
    const p = planOf(fakeFp2("old"), THUMBS_MODE);
    const v = await t.runJob(MEDIA_THUMBS, params({ fingerprint: fakeFp2("old"), key: p.key, projectId: pid, asset: ids.a1 }), { project: pid });
    expect(v.error).toMatchObject({ code: "ASSET_CHANGED", details: { asset: ids.a1, reason: "fingerprint" } });
  }, 240_000);
});

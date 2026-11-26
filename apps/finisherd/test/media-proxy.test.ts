// `media.proxy` (6B-1 plan Task 14): the kind's shape (background, cold, resources and codec by
// the capability report, the cache key as its identity, `rememberPoison`), the whole job through a
// real `fin-workers media` and the media cache (the RPC's answer, a hit on the second ask, the
// status of each tier, `PROXY_UNAVAILABLE` while one is made), a library file through the
// `proxy540` stage's params, the first-use `1080` proxy, and the typed refusals. The worker scales
// on the GPU (`FIN_GPU`; skipped without an adapter unless `FIN_REQUIRE_GPU=1`).
import { mkdirSync, mkdtempSync, realpathSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";
import type { FinError, JobView } from "@finisher/contracts";
import { type EntryMeta, type ProxyParams, type ProxyResult, SCHEMA_VERSION } from "@finisher/core-types";
import { blake3Hex, Engine, MediaCache, mediaProxyPlan, mediaVersions, resolveMemoryRule, validateJobParams } from "@finisher/fin-node";
import { Effect, Exit, Scope } from "effect";
import { afterAll, afterEach, beforeAll, describe, expect, test, vi } from "vitest";
import { toFinError } from "../src/errors.ts";
import { makeKindRegistry } from "../src/jobs/kinds.ts";
import { registerMediaKinds } from "../src/jobs/kinds/media.register.ts";
import { INTRA_MIN_FPS, MEDIA_PROXY, codecGuidance, decodersOf, encodeRefusal, hardwareEncoder, intraOk, mediaProxyKind, proxyCodec, proxyDedupe, proxyResources, withGuidance } from "../src/jobs/kinds/media.proxy.ts";
import { mediaCapabilities } from "../src/media/caps.ts";
import { BATCH_MEMORY, BATCH_MEMORY_LARGE } from "../src/media/memory.ts";
import { MEDIA_CAPABILITIES } from "../src/jobs/kinds/media.capabilities.ts";
import type { MediaCacheService } from "../src/media/cache.ts";
import { MEDIA_SYSTEM_OWNER, makeProxyService, type ProxyServiceDeps, proxyUnavailable, sourceAudioOf } from "../src/media/proxy.ts";
import { mediaWiring } from "../src/media/wiring.ts";
import { makeProjectRegistry } from "../src/projects.ts";
import { PROXY540_STAGE, proxy540Stage } from "../src/media/stages.ts";
import type { StageFile } from "../src/library/api.ts";
import { closeTestEngines, testEngine, until } from "./support/jobs.ts";
import { fakeFp2, inProject, makeAv1Fixture, projectLocation, testFaultFp, testRoots } from "./support/media.ts";
import { libraryExpect } from "./support/library-expect.ts";
import { closeCaches, openCache } from "./support/media-caches.ts";

const GPU_REQUIRED = process.env.FIN_REQUIRE_GPU === "1";
const OWNER = { kind: "local", id: "local" } as const;
const GiB = 1024 ** 3;

let work: string;
let media: string;
const engines: Engine[] = [];

/**
 * The fixture's frame: at least 128 px tall, the smallest a hardware H.264 MFT measured here opens
 * (AMD's refuses 160×90, #708, so the proxy would rightly fall back to Microsoft's).
 */
const [W, H] = [256, 144];

beforeAll(() => {
  if (process.platform === "linux") process.env.FIN_GPU ??= "software";
  work = realpathSync(mkdtempSync(join(tmpdir(), "fin-proxy-")));
  media = join(work, "clip.mp4");
  makeAv1Fixture(media, 12, `${W}x${H}`);
}, 600_000);

afterEach(async () => {
  await closeTestEngines();
  for (const e of engines.splice(0)) await e.close();
  await closeCaches();
});

afterAll(() => rmSync(work, { recursive: true, force: true }));

/** A v1 report: dav1d decodes AV1, SVT-AV1 encodes it (no hardware). */
const V1 = { codecs: { video: [{ codec: "av1", decode: "software", encode: "software", backends: ["dav1d", "svt-av1"] }, { codec: "h264", decode: "none", encode: "none", backends: [] }] }, gpu: null, worker: { version: "0", renderVersion: 2 } };
/** A v2 report with a hardware H.264 encoder (a Mac's VideoToolbox). */
const V2_HW = {
  codecs: [
    { codec: "av1", decode: "hardware", encode: "none", backends: [{ name: "videotoolbox", class: "os", direction: "decode", hw: true }] },
    { codec: "h264", decode: "hardware", encode: "hardware", backends: [{ name: "videotoolbox", class: "os", direction: "decode", hw: true }, { name: "videotoolbox", class: "os", direction: "encode", hw: true }] },
  ],
  encoders: [{ backend: "videotoolbox", class: "os", codec: "h264", hw: true, intraOnly: false }],
};

/**
 * What the live report (this machine's worker, 6B-1 Task 8) makes of the AV1 fixture: the codec
 * Decision 5 picks, the key the host plans, the decoder and the encoder the worker opens
 * (VideoToolbox on a Mac with AV1 decode and hardware H.264; dav1d and SVT-AV1 elsewhere).
 */
function live(report: unknown, fp: string, tier: "540" | "1080" = "540") {
  const codec = proxyCodec(report);
  const plan = mediaProxyPlan({ fingerprint: fp, tier, codec, sourceCodec: "av1", decoders: decodersOf(report, "av1") });
  const encoders = (report as { encoders?: Array<{ backend: string; class: string; codec: string; hw: boolean }> }).encoders ?? [];
  const encoder = encoders.find((e) => e.codec === codec && (codec !== "h264" || e.hw)) ?? { backend: "svt-av1", class: "software", hw: false };
  const row = (report as { codecs?: Array<{ codec: string; bitDepth?: number; backends: Array<{ name: string; direction: string; hw: boolean }> }> }).codecs?.find((c) => c.codec === "av1" && c.bitDepth === 8);
  const dec = row?.backends.find((b) => b.direction === "decode") ?? { name: "dav1d", hw: false };
  return { codec, key: plan.key as string, decoderClass: plan.decoderClass as ProxyParams["decoderClass"], decoder: dec.name, decoderHw: dec.hw, encoder };
}

/** `params()` as the live report plans them. */
function liveParams(report: unknown, over: { [K in keyof ProxyParams]?: ProxyParams[K] | undefined } = {}): ProxyParams {
  const l = live(report, (over.fingerprint as string | undefined) ?? fakeFp2("a1"), (over.tier as "540" | "1080" | undefined) ?? "540");
  return params({ codec: l.codec, decoderClass: l.decoderClass, key: l.key, ...over });
}

function keyOf(fp: string, tier: "540" | "1080" = "540", codec: "av1" | "h264" = "av1"): string {
  return mediaProxyPlan({ fingerprint: fp, tier, codec, sourceCodec: "av1", decoders: ["dav1d"] }).key;
}

function params(over: { [K in keyof ProxyParams]?: ProxyParams[K] | undefined } = {}): ProxyParams {
  const p = { fingerprint: fakeFp2("a1"), tier: "540", codec: "av1", decoderClass: "software", audio: "none", key: keyOf(fakeFp2("a1")), asset: "a1", ...over } as Record<string, unknown>;
  for (const k of Object.keys(p)) if (p[k] === undefined) delete p[k];
  return p as unknown as ProxyParams;
}

describe("the kind", () => {
  const kind = (report: unknown = V1) => mediaProxyKind({ serverData: "/sd", projects: { onBranch: () => Effect.die(0) }, cache: () => undefined, report: () => report });

  test("background, cold, a batch of the fingerprint, identity by the cache key, poison remembered", () => {
    const k = kind();
    expect(k).toMatchObject({ kind: MEDIA_PROXY, version: 1, family: "media", warm: false, defaultPriority: "background", qos: "background", rememberPoison: true });
    expect(k.batch!.items(params())).toEqual([fakeFp2("a1")]);
    expect(k.dedupe!(params())).toBe(proxyDedupe(params()));
    expect(k.dedupe!(params())).toBe(JSON.stringify([MEDIA_PROXY, keyOf(fakeFp2("a1"))]));
    // Another fingerprint (or RENDER_VERSION, which is in the key) is another job.
    expect(k.dedupe!(params({ fingerprint: fakeFp2("2"), key: keyOf(fakeFp2("2")) }))).not.toBe(k.dedupe!(params()));
    const memory = k.memory as (p: ProxyParams) => unknown;
    expect(memory(params())).toEqual(BATCH_MEMORY);
    expect(memory(params({ display: { width: 3840, height: 2160 } }))).toEqual(BATCH_MEMORY_LARGE);
    expect(resolveMemoryRule(BATCH_MEMORY, 8 * GiB)).toBe(2 * GiB);
    // A project asset reads its manifest; a library file needs none.
    const files = k.files as (p: ProxyParams) => ReadonlyArray<{ name: string }>;
    expect(files(params()).map((f) => f.name)).toEqual(["in/manifest.json", "in/inputs.json", "in/inputs.local.json", "out/"]);
    expect(files(params({ asset: undefined, file: { library: "l1", input: "library:l1", rel: { components: [] }, expect: {} } })).map((f) => f.name)).toEqual(["in/inputs.json", "in/inputs.local.json", "out/"]);
  });

  test("intra-only 540 follows the probe's measured speed (Decision 8)", () => {
    const enc = (over: Record<string, unknown>) => ({ ...V2_HW, encoders: [{ backend: "videotoolbox", class: "os", codec: "h264", hw: true, ...over }] });
    expect(intraOk(enc({ intraOnly: true, intraFps: INTRA_MIN_FPS }), "h264")).toBe(true);
    expect(intraOk(enc({ intraOnly: true, intraFps: INTRA_MIN_FPS - 1 }), "h264")).toBe(false);
    expect(intraOk(enc({ intraOnly: false, intraFps: 900 }), "h264")).toBe(false);
    expect(intraOk(enc({ intraOnly: true }), "h264")).toBe(false);
    expect(intraOk(enc({ intraOnly: true, intraFps: 900, hw: false }), "h264")).toBe(false);
    expect(intraOk(V1, "av1")).toBe(false);
    expect(INTRA_MIN_FPS).toBe(240);
  });

  test("a planning refusal carries the codec row's guidance (spec §6.2)", () => {
    const linux = {
      codecs: [
        { codec: "h264", profile: "high", bitDepth: 8, decode: "none", encode: "none", backends: [], guidance: [{ code: "codecPlugin", fix: "the codec plugin decodes H.264" }, { code: "codecPlugin", fix: "the codec plugin exports H.264" }] },
      ],
      encoders: [],
    };
    // Lines without a direction (an answer from before it) count for both.
    expect(codecGuidance(linux, "h264", "decode")).toEqual([
      { code: "codecPlugin", fix: "the codec plugin decodes H.264" },
      { code: "codecPlugin", fix: "the codec plugin exports H.264" },
    ]);
    const refused = { code: "CODEC_UNAVAILABLE", message: "no decoder", details: { codec: "h264", direction: "decode" } } as unknown as FinError;
    const e = withGuidance(refused, linux, "h264");
    expect(e).toMatchObject({ code: "CODEC_UNAVAILABLE", details: { codec: "h264", direction: "decode", guidance: codecGuidance(linux, "h264", "decode") }, fix: "the codec plugin decodes H.264" });
    // Another code, an encode refusal or a row without guidance: unchanged.
    const encode = { ...refused, details: { codec: "h264", direction: "encode" } } as unknown as FinError;
    expect(withGuidance(encode, linux, "h264")).toBe(encode);
    expect(withGuidance(refused, V1, "h264")).toBe(refused);
  });

  test("a refusal takes its own direction's guidance (and lines about both)", () => {
    // Linux H.264 as the probe reports it (6B-2 Task 10): a decode gap and an encode gap, both the plugin's.
    const decodeLater = { code: "codecPlugin", direction: "decode", fix: "Finisher has no built-in H.264 or HEVC decoder on Linux: the codec plugin decodes them" };
    const plugin = { code: "codecPlugin", direction: "encode", fix: "Linux has no OS H.264 encoder: the codec plugin exports H.264" };
    const both = { code: "mediaFeaturePack", fix: "add the Media Feature Pack" };
    const linux = {
      codecs: [{ codec: "h264", profile: "high", bitDepth: 8, decode: "none", encode: "none", backends: [], guidance: [decodeLater, plugin, both] }],
      encoders: [{ backend: "svt-av1", class: "software", codec: "av1", hw: false, intraOnly: false }],
    };
    const strip = ({ direction: _d, ...g }: { direction?: string; code: string; fix: string }) => g;
    expect(codecGuidance(linux, "h264", "encode")).toEqual([strip(plugin), both]);
    expect(codecGuidance(linux, "h264", "decode")).toEqual([strip(decodeLater), both]);
    const enc = encodeRefusal(linux, "h264");
    expect(enc).toMatchObject({ code: "CODEC_UNAVAILABLE", details: { codec: "h264", direction: "encode", guidance: [strip(plugin), both] }, fix: plugin.fix });
    const refused = { code: "CODEC_UNAVAILABLE", message: "no decoder", details: { codec: "h264", direction: "decode" } } as unknown as FinError;
    expect(withGuidance(refused, linux, "h264")).toMatchObject({ details: { guidance: [strip(decodeLater), both] }, fix: decodeLater.fix });
  });

  test("an explicit codec the report has no encoder for is refused with its guidance (an excluded encoder)", () => {
    const hungFix = "the hardware encoder did not finish the capability probe's test clip in time";
    const starved = {
      codecs: [{ codec: "h264", profile: "high", bitDepth: 8, decode: "hardware", encode: "none", backends: [{ name: "videotoolbox", class: "os", direction: "decode", hw: true }], guidance: [{ code: "gpuDriver", fix: hungFix }] }],
      encoders: [{ backend: "svt-av1", class: "software", codec: "av1", hw: false, intraOnly: false }],
      excluded: [{ backend: "videotoolbox", class: "os", codec: "h264", reason: "hung", code: "ENCODER_HUNG" }],
    };
    // `os` as the worker's own refusal names it (Rust's `std::env::consts::OS`; spec §17).
    const os = { darwin: "macos", win32: "windows" }[process.platform as string] ?? process.platform;
    expect(encodeRefusal(starved, "h264")).toMatchObject({ code: "CODEC_UNAVAILABLE", details: { codec: "h264", direction: "encode", os, guidance: [{ code: "gpuDriver", fix: hungFix }] }, fix: hungFix });
    // A codec the report encodes, and a v1 answer (the worker answers then): no refusal.
    expect(encodeRefusal(starved, "av1")).toBeUndefined();
    expect(encodeRefusal(V2_HW, "h264")).toBeUndefined();
    expect(encodeRefusal(V1, "h264")).toBeUndefined();
    // Without guidance the fix points at the report.
    expect(encodeRefusal({ codecs: [], encoders: [] }, "h264")?.fix).toMatch(/fin media caps/);
  });

  test("codec and resources follow the capability report (Decisions 5, 18)", () => {
    expect(proxyCodec(V1)).toBe("av1");
    expect(proxyCodec(V2_HW)).toBe("h264");
    expect(proxyCodec(undefined)).toBe("av1");
    expect(hardwareEncoder(V1, "av1")).toBe(false);
    expect(proxyResources(V1, "av1")).toEqual(["gpu", "cpu"]);
    expect(proxyResources(V2_HW, "h264")).toEqual(["gpu", "hwenc"]);
    expect(proxyResources(V2_HW, "av1")).toEqual(["gpu", "cpu"]);
    const resources = kind(V2_HW).resources as (p: ProxyParams) => unknown;
    expect(resources(params({ codec: "h264" }))).toEqual(["gpu", "hwenc"]);
    // v1 lists both directions' backends; v2 only its decode rows count.
    expect(decodersOf(V1, "av1")).toEqual(["dav1d", "svt-av1"]);
    expect(decodersOf(V2_HW, "h264")).toEqual(["videotoolbox"]);
    expect(decodersOf(V1, "vp9")).toEqual([]);
  });

  test("params are fin-media's ProxyParams with one source and a key", () => {
    expect(validateJobParams(MEDIA_PROXY, 1, params())).toMatchObject({ ok: true });
    expect(validateJobParams(MEDIA_PROXY, 1, params({ asset: undefined }))).toMatchObject({ ok: false });
    expect(validateJobParams(MEDIA_PROXY, 1, params({ key: "x" }))).toMatchObject({ ok: false });
    expect(validateJobParams(MEDIA_PROXY, 1, { ...params(), path: "/etc/passwd" })).toMatchObject({ ok: false });
    expect(validateJobParams(MEDIA_PROXY, 1, { ...params(), tier: "720" })).toMatchObject({ ok: false });
  });

  // 6C Task 20 review (S1): what this build reads of the source's audio is in the key, so an entry
  // made without a decoder is not served once one exists.
  test("the key names the source's audio: none, unavailable or the decoder's class", () => {
    const plan = (sourceAudio?: { container: string; codec: string }) =>
      mediaProxyPlan({ fingerprint: "fp", tier: "540", codec: "av1", sourceCodec: "av1", decoders: ["dav1d"], ...(sourceAudio === undefined ? {} : { sourceAudio }) });
    const none = plan();
    const opus = plan({ container: "mp4", codec: "opus" });
    const webm = plan({ container: "webm", codec: "opus" });
    const ac3 = plan({ container: "mov", codec: "ac3" });
    expect([none.audio, opus.audio, webm.audio, ac3.audio]).toEqual(["none", { decoded: "software" }, "unavailable", "unavailable"]);
    expect(new Set([none.key, opus.key, webm.key]).size).toBe(3);
    expect(ac3.key).toBe(webm.key);
    expect(sourceAudioOf({ container: "mp4", audio: { codec: "aac" } })).toEqual({ container: "mp4", codec: "aac" });
    expect(sourceAudioOf({ container: "mp4" })).toBeUndefined();
    // The params carry it; a params without one is refused.
    expect(validateJobParams(MEDIA_PROXY, 1, params({ audio: { decoded: "software" } }))).toMatchObject({ ok: true });
    expect(validateJobParams(MEDIA_PROXY, 1, params({ audio: undefined }))).toMatchObject({ ok: false });
  });

  test("the key is planned with the report's decoder; a codec nothing decodes is CODEC_UNAVAILABLE", () => {
    const sw = mediaProxyPlan({ fingerprint: "fp", tier: "540", codec: "av1", sourceCodec: "av1", decoders: decodersOf(V1, "av1") });
    expect(sw).toMatchObject({ decoder: "dav1d", decoderClass: "software" });
    const os = mediaProxyPlan({ fingerprint: "fp", tier: "540", codec: "av1", sourceCodec: "av1", decoders: decodersOf(V2_HW, "av1") });
    expect(os.decoderClass).toBe("os");
    expect(os.key).not.toBe(sw.key);
    let err: unknown;
    try {
      mediaProxyPlan({ fingerprint: "fp", tier: "540", codec: "av1", sourceCodec: "h264", decoders: decodersOf(V1, "h264") });
    } catch (e) {
      err = e;
    }
    expect(err).toMatchObject({ code: "CODEC_UNAVAILABLE", details: { direction: "decode" } });
  });

  test("PROXY_UNAVAILABLE names the asset, the tier and the job", () => {
    expect(proxyUnavailable("a1", "1080", "j9")).toMatchObject({ code: "PROXY_UNAVAILABLE", details: { asset: "a1", tier: "1080", job: "j9" } });
  });
});

const tx = (txId: string, baseRev: number, ops: unknown[]) => JSON.stringify({ txId, author: "test", branch: "main", baseRev, schemaVersion: SCHEMA_VERSION, ops });

/** A project with asset `a1` (fingerprint `fp`) on the clip, and `a2` audio-only. */
// The clip is copied into the project folder: a relative original is granted whatever its
// made-up (or `testFaultFp`) fingerprint (6E Task 7b re-check).
async function project(serverData: string, fp: string): Promise<{ engine: Engine; dir: string; ids: { a1: string; a2: string } }> {
  const dir = join(mkdtempSync(join(work, "proj-")), "p");
  const engine = await Engine.create(serverData, dir, "Proxy", "30");
  engines.push(engine);
  const { bindings } = JSON.parse(
    await engine.commit(
      tx("t1", 0, [
        { op: "asset.add", id: "$a1", location: projectLocation(inProject(dir, media)), duration: "2/5", video: { width: W, height: H, rate: "30" }, fingerprint: fp },
        { op: "asset.add", id: "$a2", location: projectLocation(inProject(dir, join(work, "sound.wav"))), duration: "1", audio: { sampleRate: 48000, channels: 2 }, fingerprint: fakeFp2("sound") },
      ]),
    ),
  ) as { bindings: { $a1: string; $a2: string } };
  return { engine, dir, ids: { a1: bindings.$a1, a2: bindings.$a2 } };
}

/** A real engine with the media kinds, the cache and the proxy service over one project. */
async function setup(fp = fakeFp2("a1"), engineOpts: { diagnostics?: () => boolean } = {}) {
  const serverData = realpathSync(mkdtempSync(join(work, "sd-")));
  const { engine, dir, ids } = await project(serverData, fp);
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
    register: (r) => registerMediaKinds(r, { serverData, projects, proxy: { cache: () => cache, report: () => caps?.current() } }),
    ...engineOpts,
  });
  caps = mediaCapabilities({ engine: t.engine });
  const registry = {
    ensure: () => Effect.void,
    resolveBranch: (_: string, b: string) => Effect.succeed(b),
    snapshot: (_: string, b: string) => Effect.tryPromise({ try: async () => JSON.parse(await engine.snapshot(b)) as { rev: number; project: unknown; generation: { incarnation: string; n: number } }, catch: toFinError }),
    dirOf: projects.dirOf,
  };
  const proxies = makeProxyService({ registry, engine: t.engine, capabilities: caps, cache: () => cache });
  // The live report (the worker's backends, 6B-1 Task 8), asked once: the plans follow it.
  const report: unknown = await Effect.runPromise(caps(OWNER));
  return { t, cache, engine, proxies, caps, report, registry, serverData, ids, pid: engine.projectId };
}

const run = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(e);
const fail = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(Effect.flip(e));

/** Whether a failed job is the GPU's absence (the test then stops, unless the GPU is required). */
function noGpu(e: { code: string } | null | undefined): boolean {
  if (e?.code !== "GPU_UNAVAILABLE") return false;
  if (GPU_REQUIRED) throw new Error("FIN_REQUIRE_GPU=1 but the worker has no GPU adapter");
  console.warn("media.proxy: no GPU adapter here; set FIN_REQUIRE_GPU=1 to fail instead");
  return true;
}

describe("the job and the RPCs", () => {
  test("a proxy is made, committed and served; the second ask is a cache hit", async () => {
    const { cache, proxies, pid, report, ids } = await setup();
    const made = await Effect.runPromise(Effect.result(proxies.request(OWNER, { projectId: pid, asset: ids.a1 })));
    if (made._tag === "Failure" && noGpu(made.failure)) return;
    if (made._tag === "Failure") throw made.failure;
    const a = made.success;
    const l = live(report, fakeFp2("a1"));
    expect(a).toMatchObject({ asset: ids.a1, tier: "540", codec: l.codec, state: "ready", key: l.key });
    const r = a.result;
    expect(r).toMatchObject({ key: a.key, tier: "540", codec: l.codec, backend: l.encoder.backend, class: l.encoder.class, decoderName: l.decoder, frames: 12, dimensions: { width: W, height: H } });
    // Committed for the project that asked.
    const meta = (await cache.lookup(a.key)) as EntryMeta;
    expect(meta).toMatchObject({ recipe: "proxy-540", fingerprint: fakeFp2("a1"), decoderClass: l.decoderClass, encoder: { backend: l.encoder.backend, class: l.encoder.class } });
    expect(meta.files.map((f) => f.name)).toEqual(["proxy.mp4", "table.bin"]);
    expect(await cache.projectsOf(a.key)).toEqual([pid]);
    expect(statSync(join(cache.entryDir(a.key)!, "proxy.mp4")).size).toBe(meta.files[0]!.bytes);
    // Asked again: answered from the cache, no job.
    expect(await run(proxies.request(OWNER, { projectId: pid, asset: ids.a1 }))).toEqual({ asset: ids.a1, tier: "540", codec: l.codec, key: a.key, state: "ready", cached: true, job: null });
    // The status: 540 ready, 1080 none (the preferred codec's key).
    const s = await run(proxies.status(OWNER, { projectId: pid, asset: ids.a1 }));
    expect(s).toEqual({
      asset: ids.a1,
      fingerprint: fakeFp2("a1"),
      tiers: [
        { tier: "540", state: "ready", key: a.key, codec: l.codec },
        { tier: "1080", state: "none", key: live(report, fakeFp2("a1"), "1080").key, codec: l.codec },
      ],
    });
  }, 180_000);

  test("a consumer needing a proxy being made gets PROXY_UNAVAILABLE, then the entry", async () => {
    const { t, proxies, pid, ids } = await setup();
    const e = await fail(proxies.ensure(OWNER, { projectId: pid, asset: ids.a1, tier: "1080" }));
    expect(e).toMatchObject({ code: "PROXY_UNAVAILABLE", details: { asset: ids.a1, tier: "1080" } });
    const job = (e.details as { job: string }).job;
    const s = await run(proxies.status(OWNER, { projectId: pid, asset: ids.a1 }));
    expect(s.tiers[1]).toMatchObject({ tier: "1080", job });
    const done = await t.wait(job, 120_000);
    if (done.state === "failed" && noGpu(done.error)) return;
    expect(done.state, JSON.stringify(done.error)).toBe("succeeded");
    const meta = await run(proxies.ensure(OWNER, { projectId: pid, asset: ids.a1, tier: "1080" }));
    expect(meta).toMatchObject({ recipe: "proxy-1080", fingerprint: fakeFp2("a1") });
  }, 180_000);

  test("dedupe_coalesces_identical_requests", async () => {
    const { t, pid, report, ids } = await setup();
    const p = liveParams(report, { projectId: pid, branch: "main", asset: ids.a1 });
    const [a, b] = await Promise.all([t.submit(MEDIA_PROXY, p, { project: pid }), t.submit(MEDIA_PROXY, p, { project: pid })]);
    expect(b.id).toBe(a.id);
    // Another tier is another key, so another job.
    const c = await t.submit(MEDIA_PROXY, liveParams(report, { projectId: pid, tier: "1080", asset: ids.a1 }), { project: pid });
    expect(c.id).not.toBe(a.id);
    await t.wait(a.id, 120_000);
    await t.wait(c.id, 120_000);
  }, 180_000);

  test("poison_remembered_until_fingerprint_changes", async () => {
    // Test builds of the worker abort on a `crash` fingerprint (`testFaultFp`).
    const fp = testFaultFp("crash", "a1");
    const { t, pid, report, ids } = await setup(fp);
    const p = liveParams(report, { fingerprint: fp, projectId: pid, asset: ids.a1 });
    const first = await t.runJob(MEDIA_PROXY, p, { project: pid });
    expect(first.state).toBe("failed");
    expect(first.error?.code).toBe("POISON_ITEM");
    // The same item again: the poisoned job answers, nothing runs.
    const again = await t.submit(MEDIA_PROXY, p, { project: pid });
    expect(again.id).toBe(first.id);
    // Another fingerprint (the content changed) is another key, and runs.
    const fp2 = testFaultFp("crash", "a2");
    const other = await t.submit(MEDIA_PROXY, liveParams(report, { fingerprint: fp2, projectId: pid, asset: ids.a1 }), { project: pid });
    expect(other.id).not.toBe(first.id);
    await t.wait(other.id, 120_000);
  }, 180_000);

  test("an H.264 proxy without a hardware encoder fails CODEC_UNAVAILABLE with guidance", async () => {
    if (process.platform !== "linux") return;
    const { proxies, pid, ids } = await setup();
    const e = await fail(proxies.request(OWNER, { projectId: pid, asset: ids.a1, codec: "h264" }));
    if (noGpu(e)) return;
    expect(e).toMatchObject({ code: "CODEC_UNAVAILABLE", details: { direction: "encode" } });
    expect(e.fix).toBeTruthy();
  }, 180_000);

  test("an explicit codec whose encoder the probe left out is refused before any job", async () => {
    const { t, cache, registry, report, pid, ids } = await setup();
    // The live report with H.264's encoders left out (VideoToolbox's test clip hung, say).
    const r = report as { encoders: Array<{ codec: string }> };
    const starved = { ...r, encoders: r.encoders.filter((e) => e.codec !== "h264"), excluded: [{ backend: "videotoolbox", class: "os", codec: "h264", reason: "hung", code: "ENCODER_HUNG" }] };
    const capabilities = Object.assign(() => Effect.succeed(starved as never), { current: () => starved as never, dispose: () => undefined });
    const proxies = makeProxyService({ registry, engine: t.engine, capabilities, cache: () => cache });
    const e = await fail(proxies.request(OWNER, { projectId: pid, asset: ids.a1, codec: "h264" }));
    expect(e).toMatchObject({ code: "CODEC_UNAVAILABLE", details: { codec: "h264", direction: "encode" } });
    expect(t.engine.list({ kind: MEDIA_PROXY }).jobs).toHaveLength(0);
  }, 180_000);

  test("an audio asset, an unknown asset and a moved fingerprint are refused", async () => {
    const { t, proxies, pid, ids } = await setup();
    expect((await fail(proxies.request(OWNER, { projectId: pid, asset: ids.a2 }))).code).toBe("ASSET_TYPE_UNSUPPORTED");
    expect((await fail(proxies.request(OWNER, { projectId: pid, asset: "a404" }))).code).toBe("ASSET_NOT_FOUND");
    const v = await t.runJob(MEDIA_PROXY, params({ projectId: pid, asset: ids.a1, fingerprint: fakeFp2("old"), key: keyOf(fakeFp2("old")) }), { project: pid });
    expect(v.error).toMatchObject({ code: "ASSET_CHANGED", details: { asset: ids.a1, reason: "fingerprint" } });
  }, 180_000);
});

/** The clip as a library catalogue would hand it to the stage. */
function stageFile(probe: unknown): StageFile {
  const s = statSync(media, { bigint: true });
  return {
    library: "l1",
    fileId: 1,
    root: dirname(media),
    rel: { components: [Buffer.from(basename(media)).toString("base64")] },
    display: basename(media),
    expect: libraryExpect(media),
    hydrate: false,
    fp: fakeFp2("lib"),
    size: Number(s.size),
    kind: "media",
    probe,
    storage: "local",
  } as StageFile;
}

describe("diagnostics (6B-1 Task 19)", () => {
  test("a media.proxy job's job.done carries the media object; its encoder is in it and in render.stats", async () => {
    const { t, proxies, pid, serverData, report, ids } = await setup(fakeFp2("diag"), { diagnostics: () => true });
    const made = await Effect.runPromise(Effect.result(proxies.request(OWNER, { projectId: pid, asset: ids.a1 })));
    if (made._tag === "Failure" && noGpu(made.failure)) return;
    if (made._tag === "Failure") throw made.failure;
    const done = await until(() => t.sink.done.find((d) => d.kind === MEDIA_PROXY));
    expect(done.outcome).toBe("succeeded");
    const l = live(report, fakeFp2("diag"));
    expect(done.extra?.["media"]).toEqual({ codec: "av1", backend: l.decoder, hw: l.decoderHw, resolution: "sd", frames: 12, rtFactorMilli: expect.any(Number), cacheHit: false, copyPath: "copy", encoder: { codec: l.codec, backend: l.encoder.backend, hw: l.encoder.hw } });
    const stats = t.sink.forwarded.filter((f) => f.kind === "render.stats").map((f) => f.payload as { phase: string; backend: string; histogram: { count: number } });
    const encode = stats.filter((s) => s.phase === "encode" && s.backend === l.encoder.backend).reduce((n, s) => n + s.histogram.count, 0);
    expect(encode).toBe(13);
    expect(JSON.stringify([done.extra, stats])).not.toContain(serverData);
  }, 180_000);

  test("with diagnostics off the proxy's job.done has no media object", async () => {
    const { t, proxies, pid, ids } = await setup(fakeFp2("quiet"));
    const made = await Effect.runPromise(Effect.result(proxies.request(OWNER, { projectId: pid, asset: ids.a1 })));
    if (made._tag === "Failure" && noGpu(made.failure)) return;
    if (made._tag === "Failure") throw made.failure;
    const done = await until(() => t.sink.done.find((d) => d.kind === MEDIA_PROXY));
    expect(done.extra ?? {}).not.toHaveProperty("media");
    expect(t.sink.forwarded).toEqual([]);
  }, 180_000);
});

describe("the proxy540 stage", () => {
  const video = { media: { video: { codec: "av1", display: { width: 160, height: 90 } } } };

  test("it applies to video files this machine decodes, at <recipe>.<RENDER_VERSION>", () => {
    const s = proxy540Stage({ report: () => V1, cache: () => undefined });
    const v = mediaVersions();
    expect(s).toMatchObject({ name: PROXY540_STAGE, jobKind: MEDIA_PROXY, batch: 1, version: `${v.recipes["proxy-540"]}.${v.renderVersion}` });
    expect(s.appliesTo(stageFile(video))).toBe(true);
    // Audio-only, not media, or a codec nothing here decodes: skipped.
    expect(s.appliesTo(stageFile({ media: { audio: { codec: "aac" } } }))).toBe(false);
    expect(s.appliesTo({ ...stageFile(video), kind: "image" })).toBe(false);
    expect(s.appliesTo(stageFile({ media: { video: { codec: "h264" } } }))).toBe(false);
    const p = s.params([stageFile(video)], { library: "l1", pools: {} as never }) as ProxyParams;
    expect(p).toMatchObject({ fingerprint: fakeFp2("lib"), tier: "540", codec: "av1", decoderClass: "software", audio: "none", key: keyOf(fakeFp2("lib")), display: { width: 160, height: 90 } });
    expect(p.file).toMatchObject({ library: "l1", root: dirname(media), hydrate: false });
    expect(p.asset).toBeUndefined();
  });

  test("the stage runs for a library file: the entry is committed and isDone sees it", async () => {
    const { t, cache, report } = await setup();
    const s = proxy540Stage({ report: () => report, cache: () => cache });
    expect(await Effect.runPromise(s.isDone!(fakeFp2("lib"), stageFile(video)))).toBe(false);
    const p = s.params([stageFile(video)], { library: "l1", pools: {} as never }) as ProxyParams;
    const v: JobView = await t.runJob(MEDIA_PROXY, p, { library: "l1" });
    if (v.state === "failed" && noGpu(v.error)) return;
    expect(v.state, JSON.stringify(v.error)).toBe("succeeded");
    expect(((v.result as { items: Record<string, ProxyResult> }).items[fakeFp2("lib")])?.frames).toBe(12);
    expect(await cache.projectsOf(p.key)).toEqual([]);
    expect(await Effect.runPromise(s.isDone!(fakeFp2("lib"), stageFile(video)))).toBe(true);
  }, 180_000);
});

describe("first use", () => {
  test("each video asset gets one background 1080 proxy per run, audio none", async () => {
    const submitted: Array<{ owner: unknown; req: { params: ProxyParams; priority?: string } }> = [];
    const snapshot = {
      rev: 1,
      generation: { incarnation: "i", n: 0 },
      project: {
        assets: {
          a1: { kind: "media", location: projectLocation("clip.mp4"), fingerprint: fakeFp2("a1"), video: { width: 160, height: 90 } },
          a2: { kind: "media", location: projectLocation("x.wav"), fingerprint: fakeFp2("sound"), audio: {} },
        },
      },
    };
    const proxies = makeProxyService({
      registry: { ensure: () => Effect.void, resolveBranch: (_, b) => Effect.succeed(b), snapshot: () => Effect.succeed(snapshot), dirOf: () => work },
      engine: {
        promote: () => {},
        submit: (owner, req) => {
          submitted.push({ owner, req: req as never });
          return Effect.succeed({ id: `j${submitted.length}` } as JobView);
        },
        wait: () => Effect.die(0),
        get: () => Effect.die(0),
        failQueued: () => Effect.die(0),
      },
      capabilities: () => Effect.succeed(V1),
      cache: () => undefined,
    });
    proxies.used("p1");
    proxies.used("p1");
    await new Promise((r) => setTimeout(r, 200));
    expect(submitted).toHaveLength(1);
    expect(submitted[0]!.owner).toEqual(MEDIA_SYSTEM_OWNER);
    expect(submitted[0]!.req.params).toMatchObject({ tier: "1080", codec: "av1", fingerprint: fakeFp2("a1"), asset: "a1", key: keyOf(fakeFp2("a1"), "1080") });
    // The kind's background priority (no explicit one).
    expect(submitted[0]!.req.priority).toBeUndefined();
  }, 60_000);
});

describe("registration", () => {
  test("media.proxy registers with the media kinds when the proxy deps are given", () => {
    const r = makeKindRegistry();
    registerMediaKinds(r, { serverData: "/sd", projects: { prepareMediaJob: () => Effect.die(0), dirOf: () => undefined, onBranch: () => Effect.die(0) } });
    expect(r.kind(MEDIA_PROXY)).toBeUndefined();
    const r2 = makeKindRegistry();
    registerMediaKinds(r2, { serverData: "/sd", projects: { prepareMediaJob: () => Effect.die(0), dirOf: () => undefined, onBranch: () => Effect.die(0) }, proxy: { cache: () => undefined, report: () => undefined } });
    expect(r2.kind(MEDIA_PROXY)?.warm).toBe(false);
  });
});

// Review of Task 14 (Claude Opus 5.5 reviewer): failed jobs, stale stage entries, first use.

const failedView = (id: string, code: string): JobView => ({ id, state: "failed", finishedAt: 1, error: { code, message: code, details: {} } }) as unknown as JobView;
const SNAP = {
  rev: 1,
  generation: { incarnation: "i", n: 0 },
  project: {
    assets: {
      a1: { kind: "media", location: projectLocation("clip.mp4"), fingerprint: fakeFp2("a1"), video: { width: 160, height: 90 } },
      a3: { kind: "media", location: projectLocation("clip.mp4"), fingerprint: fakeFp2("a3"), video: { width: 160, height: 90 } },
      a2: { kind: "media", location: projectLocation("x.wav"), fingerprint: fakeFp2("sound"), audio: {} },
    },
  },
};

/** A proxy service over fakes: the submits, the snapshots and probes it made, and the jobs' views. */
function fakeService(over: { submit?: (n: number) => JobView; capabilities?: ProxyServiceDeps["capabilities"]; cache?: MediaCache; onWait?: (id: string) => void; busy?: number } = {}) {
  const submitted: Array<{ owner: unknown; req: { params: ProxyParams; priority?: string } }> = [];
  const views = new Map<string, JobView>();
  const counts = { snapshots: 0, probes: 0, branches: [] as string[], busy: over.busy ?? 0 };
  const proxies = makeProxyService({
    registry: {
      ensure: () => Effect.void,
      resolveBranch: (_, b) => Effect.succeed(b),
      // `busy`: that many snapshots answer ENGINE_BUSY first (a long call has the project).
      snapshot: (_, b) => Effect.suspend(() => (counts.busy > 0 ? (counts.busy--, Effect.fail(finErrorOf("ENGINE_BUSY"))) : Effect.sync(() => (counts.snapshots++, counts.branches.push(b), SNAP)))),
      dirOf: () => work,
    },
    engine: {
      promote: () => {},
      submit: (owner, req) =>
        Effect.sync(() => {
          submitted.push({ owner, req: req as never });
          const v = over.submit?.(submitted.length) ?? ({ id: `j${submitted.length}`, state: "queued" } as JobView);
          views.set(v.id, v);
          return v;
        }),
      wait: (ids) => Effect.sync(() => ids.map((id) => (over.onWait?.(id), views.get(id)!))),
      get: (id) => Effect.sync(() => views.get(id)!),
      failQueued: (id, error) =>
        Effect.sync(() => {
          const v = views.get(id)!;
          if (v.state === "queued") views.set(id, { ...v, state: "failed", error: { code: error.code, message: error.message, details: {} } } as JobView);
          return views.get(id)!;
        }),
    },
    capabilities: over.capabilities ?? (() => Effect.succeed(V1)),
    cache: () => over.cache,
    probe: async () => (counts.probes++, JSON.stringify({ media: { video: { codec: "av1" } } })),
  });
  return { proxies, submitted, views, counts };
}

describe("a proxy that failed", () => {
  test("ensure answers a poisoned job with its error, and does not submit it again", async () => {
    const { proxies, submitted } = fakeService({ submit: (n) => failedView(`j${n}`, "POISON_ITEM") });
    const e = await fail(proxies.ensure(OWNER, { projectId: "p1", asset: "a1" }));
    expect(e.code).toBe("POISON_ITEM");
    expect((await fail(proxies.ensure(OWNER, { projectId: "p1", asset: "a1" }))).code).toBe("POISON_ITEM");
    expect(submitted).toHaveLength(1);
    // An explicit request without waiting is answered the same way, not `making`.
    expect((await fail(proxies.request(OWNER, { projectId: "p1", asset: "a1", wait: false }))).code).toBe("POISON_ITEM");
  });

  test("a content failure is remembered per key; a transient one is submitted again", async () => {
    const { proxies, submitted, views } = fakeService();
    const first = await fail(proxies.ensure(OWNER, { projectId: "p1", asset: "a1" }));
    expect(first).toMatchObject({ code: "PROXY_UNAVAILABLE", details: { job: "j1" } });
    // A consumer is waiting: normal priority.
    expect(submitted[0]!.req.priority).toBe("normal");
    views.set("j1", failedView("j1", "MEDIA_CORRUPT"));
    expect((await fail(proxies.ensure(OWNER, { projectId: "p1", asset: "a1" }))).code).toBe("MEDIA_CORRUPT");
    expect((await fail(proxies.ensure(OWNER, { projectId: "p1", asset: "a1" }))).code).toBe("MEDIA_CORRUPT");
    expect(submitted).toHaveLength(1);
    // First use of the same key answers from memory too.
    await proxies.used("p1", ["a1"]);
    expect(submitted).toHaveLength(1);
    // Another asset whose job failed for a moment: asked again.
    expect((await fail(proxies.ensure(OWNER, { projectId: "p1", asset: "a3" }))).details).toMatchObject({ job: "j2" });
    views.set("j2", failedView("j2", "WORKER_UNAVAILABLE"));
    expect((await fail(proxies.ensure(OWNER, { projectId: "p1", asset: "a3" }))).details).toMatchObject({ job: "j3" });
  });
});

describe("first use, scanned", () => {
  test("one snapshot per scan, a commit's assets only, a transient failure tried again", async () => {
    let down = true;
    const { proxies, submitted, counts } = fakeService({
      capabilities: () => (down ? Effect.fail(finErrorOf("WORKER_UNAVAILABLE")) : Effect.succeed(V1)),
    });
    await proxies.used("p1");
    expect(counts.snapshots).toBe(1);
    expect(submitted).toHaveLength(0);
    // The worker is back: the next open asks again.
    down = false;
    await proxies.used("p1");
    expect(counts.snapshots).toBe(2);
    expect(submitted.map((s) => s.req.params.asset).sort()).toEqual(["a1", "a3"]);
    // A commit adding `a3`, asked for already: deduped before any snapshot (NODE-4).
    const probes = counts.probes;
    await proxies.used("p1", ["a3"]);
    expect(counts.snapshots).toBe(2);
    expect(counts.probes).toBe(probes);
    expect(submitted).toHaveLength(2);
  });

  test("a first-use snapshot answered ENGINE_BUSY once is read again (NODE-3 review)", async () => {
    const { proxies, submitted, counts } = fakeService({ busy: 1 });
    await proxies.used("p1", ["a1"], "br7");
    expect(counts.busy).toBe(0);
    expect(submitted.map((s) => s.req.params.asset)).toEqual(["a1"]);
  });

  test("a commit's assets are looked up on the branch it wrote on (NODE-4)", async () => {
    const { proxies, submitted, counts } = fakeService();
    await proxies.used("p1", ["a1"], "br7");
    expect(counts.branches).toEqual(["br7"]);
    expect(submitted.map((s) => s.req.params.asset)).toEqual(["a1"]);
    // Asked for once this run, whichever branch adds it next.
    await proxies.used("p1", ["a1"], "main");
    expect(counts.branches).toEqual(["br7"]);
    expect(submitted).toHaveLength(1);
  });
});

function finErrorOf(code: string): FinError {
  return { code, message: code, details: {} } as unknown as FinError;
}

describe("through the project registry", () => {
  test("a project opened before the service starts is caught up; a commit's new asset gets its proxy", async () => {
    const sd = mkdtempSync(join(work, "reg-"));
    const submitted: ProxyParams[] = [];
    const engine = {
      submit: (_: unknown, req: { kind: string; params: unknown }) =>
        Effect.sync(() => {
          if (req.kind === MEDIA_CAPABILITIES) return { id: "caps", state: "queued" } as JobView;
          submitted.push(req.params as ProxyParams);
          return { id: `j${submitted.length}`, state: "queued" } as JobView;
        }),
      wait: () => Effect.succeed([{ id: "caps", state: "succeeded", result: V1 } as unknown as JobView]),
      get: () => Effect.die(0),
      onDone: () => () => {},
    };
    const media = mediaWiring({ cache: undefined } as unknown as MediaCacheService, { onDrop: () => {} }, () => {});
    const scope = Effect.runSync(Scope.make());
    try {
      const r = await Effect.runPromise(Scope.provide(scope)(makeProjectRegistry(sd, { onOpened: media.onOpened, onCommitted: media.onCommitted })));
      const { projectId } = await Effect.runPromise(r.create(join(sd, "p"), "Reg", "30"));
      const add = (txId: string, baseRev: number, id: string, fp: string) =>
        Effect.runPromise(r.commit(projectId, { txId, author: "test", branch: "main", baseRev, schemaVersion: SCHEMA_VERSION, ops: [{ op: "asset.add", id, location: projectLocation(inProject(join(sd, "p"), media0())), duration: "2/5", video: { width: W, height: H, rate: "30" }, fingerprint: fp }] }));
      await add("t1", 0, "$a1", fakeFp2("r1"));
      await new Promise((res) => setTimeout(res, 50));
      expect(submitted).toHaveLength(0);
      media.start(engine as never, { registerStage: () => {}, registry: { list: () => [], onRootsChanged: () => () => undefined } } as never, r);
      await vi.waitFor(() => expect(submitted.map((p) => p.fingerprint)).toEqual([fakeFp2("r1")]), { timeout: 10_000 });
      await add("t2", 1, "$a2", fakeFp2("r2"));
      await vi.waitFor(() => expect(submitted.map((p) => p.fingerprint)).toEqual([fakeFp2("r1"), fakeFp2("r2")]), { timeout: 10_000 });
      expect(submitted[1]).toMatchObject({ tier: "1080", projectId, branch: "main" });
    } finally {
      await Effect.runPromise(Scope.close(scope, Exit.void));
    }
  }, 60_000);
});

const media0 = () => media;

/** Canonical JSON (fin-media's `canonical_json`). */
function canonical(v: unknown): string {
  if (Array.isArray(v)) return `[${v.map(canonical).join(",")}]`;
  if (v !== null && typeof v === "object") {
    const o = v as Record<string, unknown>;
    return `{${Object.keys(o)
      .sort()
      .map((k) => `${JSON.stringify(k)}:${canonical(o[k])}`)
      .join(",")}}`;
  }
  return JSON.stringify(v);
}

describe("the proxy540 stage's isDone", () => {
  /** Commits a `proxy-540` entry of `fp-lib` whose key input has `params` at those versions; its key. */
  const committer = (sd: string, cache: MediaCache) => async (renderVersion: number, recipeVersion: number, params: unknown) => {
    const input = { fingerprint: fakeFp2("lib"), recipe: "proxy-540", recipeVersion, params, renderVersion, decoderClass: "software" };
    const key = blake3Hex(Buffer.from(canonical(input)));
    const out = join(sd, "jobs", key.slice(0, 12), "out");
    mkdirSync(join(out, key), { recursive: true });
    writeFileSync(join(out, key, "proxy.mp4"), "mp4");
    const files = [{ name: "proxy.mp4", bytes: 3, blake3: blake3Hex(Buffer.from("mp4")) }];
    writeFileSync(join(out, key, "meta.json"), JSON.stringify({ key, ...input, files, createdAt: 1 }));
    await cache.commit(out, key, []);
    return key;
  };
  // Lazily: the clip is made before the tests run.
  const opusFile = () => stageFile({ media: { container: "mp4", video: { codec: "av1" }, audio: { codec: "opus" } } });

  test("an entry made at an older render or recipe version is not done", async () => {
    const sd = realpathSync(mkdtempSync(join(work, "stale-")));
    const cache = await openCache(sd);
    const commit = committer(sd, cache);
    const v = mediaVersions();
    const s = proxy540Stage({ report: () => V1, cache: () => cache });
    const recipe = v.recipes["proxy-540"]!;
    const params = { codec: "av1", audio: { decoded: "software" } };
    await commit(v.renderVersion - 1, recipe, params);
    await commit(v.renderVersion, recipe + 1, params);
    expect(await Effect.runPromise(s.isDone!(fakeFp2("lib"), opusFile()))).toBe(false);
    const key = await commit(v.renderVersion, recipe, params);
    expect(key).toBe((s.params([opusFile()], { library: "l1", pools: {} as never }) as ProxyParams).key);
    expect(await Effect.runPromise(s.isDone!(fakeFp2("lib"), opusFile()))).toBe(true);
  });

  // 6C Task 20 re-check: the entry must be the one the stage would plan now (its key), so a
  // silent proxy made while the audio was unavailable is made again once it decodes.
  test("an entry planned with other audio (or another decoder) is not done", async () => {
    const sd = realpathSync(mkdtempSync(join(work, "audio-")));
    const cache = await openCache(sd);
    const commit = committer(sd, cache);
    const v = mediaVersions();
    const s = proxy540Stage({ report: () => V1, cache: () => cache });
    const recipe = v.recipes["proxy-540"]!;
    await commit(v.renderVersion, recipe, { codec: "av1", audio: "unavailable" });
    expect(await Effect.runPromise(s.isDone!(fakeFp2("lib"), opusFile()))).toBe(false);
    await commit(v.renderVersion, recipe, { codec: "av1", audio: "none" });
    expect(await Effect.runPromise(s.isDone!(fakeFp2("lib"), opusFile()))).toBe(false);
    await commit(v.renderVersion, recipe, { codec: "av1", audio: { decoded: "software" } });
    expect(await Effect.runPromise(s.isDone!(fakeFp2("lib"), opusFile()))).toBe(true);
  });

  test("a file without a video track throws without its name", () => {
    const s = proxy540Stage({ report: () => V1, cache: () => undefined });
    expect(() => s.params([stageFile({ media: { audio: { codec: "aac" } } })], { library: "l1", pools: {} as never })).toThrow(/^(?!.*clip\.mp4).*$/);
  });
});

describe("a request while the first use makes the proxy", () => {
  test("media.proxy and ensure join a running background job: no job of the caller's", async () => {
    const key = keyOf(fakeFp2("a1"), "1080");
    const held = new Set<string>();
    const cache = { lookup: async (k: string) => (held.has(k) ? ({ key: k } as unknown) : null), serve: async () => undefined } as unknown as MediaCache;
    // The background job commits its proxy and succeeds while a request waits for it.
    const done = (id: string) => (held.add(key), views.set(id, { id, state: "succeeded", result: { items: { [fakeFp2("a1")]: { key } } } } as unknown as JobView));
    const { proxies, submitted, views } = fakeService({ cache, onWait: done, submit: (n) => ({ id: `j${n}`, state: "running" }) as JobView });
    await proxies.used("p1", ["a1"]);
    expect(submitted.map((s) => s.owner)).toEqual([MEDIA_SYSTEM_OWNER]);
    // A consumer is told the proxy is being made, naming no job (the server's own, which it cannot see).
    const e = await fail(proxies.ensure(OWNER, { projectId: "p1", asset: "a1" }));
    expect(e).toMatchObject({ code: "PROXY_UNAVAILABLE", details: { asset: "a1", tier: "1080" } });
    expect(e.details).not.toHaveProperty("job");
    expect(e.fix).not.toContain("<job>");
    expect(await run(proxies.request(OWNER, { projectId: "p1", asset: "a1", tier: "1080", wait: false }))).toEqual({ asset: "a1", tier: "1080", codec: "av1", key, state: "making", cached: false, job: null });
    expect(await run(proxies.request(OWNER, { projectId: "p1", asset: "a1", tier: "1080" }))).toEqual({ asset: "a1", tier: "1080", codec: "av1", key, state: "ready", cached: false, job: null, result: { key } });
    expect(submitted).toHaveLength(1);
  });
});

describe("a request while a first-use proxy is still queued", () => {
  test("takes it over: the caller's job runs at normal priority, for media.proxy and ensure", async () => {
    const { proxies, submitted, views } = fakeService();
    await proxies.used("p1", ["a1"]);
    expect(views.get("j1")!.state).toBe("queued");
    expect(await fail(proxies.ensure(OWNER, { projectId: "p1", asset: "a1" }))).toMatchObject({ code: "PROXY_UNAVAILABLE", details: { job: "j2" } });
    expect(views.get("j1")!.state).toBe("failed");
    expect(submitted.map((s) => [s.owner, s.req.priority])).toEqual([[MEDIA_SYSTEM_OWNER, undefined], [OWNER, "normal"]]);

    const other = fakeService();
    await other.proxies.used("p1", ["a1"]);
    expect(await run(other.proxies.request(OWNER, { projectId: "p1", asset: "a1", tier: "1080", wait: false }))).toMatchObject({ state: "making", job: "j2" });
    expect(other.submitted.map((s) => [s.owner, s.req.priority])).toEqual([[MEDIA_SYSTEM_OWNER, undefined], [OWNER, "normal"]]);
  });
});

// `media.pcm` (6C plan Task 18): the kind's shape (background, cold, `cpu`, the cache key as its
// identity), the key planned by `mediaPcmPlan`, the whole job through a real `fin-workers media`
// and the media cache (made, committed, a hit on the second ask), dedupe by key, a `finisherd`
// that dies mid-job (the attempt is interrupted and retried from sample 0, nothing is indexed in
// between, the entry has the same bytes), the `pcm16m` library stage, and the first-use `pcm48` of an asset put on an audio track.
// Fixtures are 16-bit WAV files written here.
import { mkdtempSync, realpathSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";
import type { FinError, JobView, Principal } from "@finisher/contracts";
import { type EntryMeta, type PcmParams, type PcmResult, SCHEMA_VERSION } from "@finisher/core-types";
import { Engine, MediaCache, mediaPcmPlan, mediaVersions, validateJobParams } from "@finisher/fin-node";
import { type Clock, Effect, Exit, Scope } from "effect";
import { afterAll, afterEach, beforeAll, describe, expect, test, vi } from "vitest";
import { finError, toFinError } from "../src/errors.ts";
import { makeKindRegistry } from "../src/jobs/kinds.ts";
import { MEDIA_CAPABILITIES } from "../src/jobs/kinds/media.capabilities.ts";
import { registerMediaKinds } from "../src/jobs/kinds/media.register.ts";
import { MEDIA_PCM, mediaPcmKind, pcmDedupe } from "../src/jobs/kinds/media.pcm.ts";
import type { StageFile, StageSpec } from "../src/library/api.ts";
import type { MediaCacheService } from "../src/media/cache.ts";
import { BATCH_MEMORY } from "../src/media/memory.ts";
import { PCM16M_STAGE, PCM_WAIT_MS, audioAssetsOf, makePcmService, pcm16mStage } from "../src/media/pcm.ts";
import { MEDIA_SYSTEM_OWNER } from "../src/media/proxy.ts";
import { CapTokens, mediaUrl } from "../src/media/cap-tokens.ts";
import { LOCAL } from "../src/principal.ts";
import { mediaWiring } from "../src/media/wiring.ts";
import { makeProjectRegistry } from "../src/projects.ts";
import { libraryExpect } from "./support/library-expect.ts";
import { fakeFp2, inProject, projectLocation, testFaultFp, testRoots } from "./support/media.ts";
import { closeCaches, openCache } from "./support/media-caches.ts";
import { closeTestEngines, testClock, testEngine, until, waitThroughBackoff } from "./support/jobs.ts";
import { backoffMs } from "../src/jobs/isolation.ts";

const OWNER = { kind: "local", id: "local" } as const;
/**
 * How long a test waits for a media job that decodes the 50 s source (once or twice): `runJob`'s
 * 20 s on a quiet machine (`FIN_STRICT_TIMING=1`), else 200 s, a hang guard inside the test's own
 * timeout (a decode slows with the host's load).
 */
const JOB_WAIT_MS = process.env.FIN_STRICT_TIMING === "1" ? 20_000 : 200_000;

let work: string;
/** 50 s at 48 kHz stereo: 2 chunks of 1,048,576 frames and one of 302,848. */
let stereo: string;
/** 1 s at 44.1 kHz mono. */
let mono: string;
const engines: Engine[] = [];

/** A 16-bit PCM WAV of a tone per channel. */
function writeWav(path: string, frames: number, rate: number, channels: number): void {
  const data = Buffer.alloc(frames * channels * 2);
  for (let i = 0; i < frames; i++) {
    for (let c = 0; c < channels; c++) {
      const x = (c === 0 ? 0.5 : 0.25) * Math.sin((2 * Math.PI * (c === 0 ? 440 : 1000) * i) / rate);
      data.writeInt16LE(Math.round(x * 32767), (i * channels + c) * 2);
    }
  }
  const h = Buffer.alloc(44);
  h.write("RIFF", 0);
  h.writeUInt32LE(36 + data.length, 4);
  h.write("WAVE", 8);
  h.write("fmt ", 12);
  h.writeUInt32LE(16, 16);
  h.writeUInt16LE(1, 20);
  h.writeUInt16LE(channels, 22);
  h.writeUInt32LE(rate, 24);
  h.writeUInt32LE(rate * channels * 2, 28);
  h.writeUInt16LE(channels * 2, 32);
  h.writeUInt16LE(16, 34);
  h.write("data", 36);
  h.writeUInt32LE(data.length, 40);
  writeFileSync(path, Buffer.concat([h, data]));
}

beforeAll(() => {
  work = realpathSync(mkdtempSync(join(tmpdir(), "fin-pcm-")));
  stereo = join(work, "stereo.wav");
  writeWav(stereo, 2_400_000, 48_000, 2);
  mono = join(work, "mono.wav");
  writeWav(mono, 44_100, 44_100, 1);
});

afterEach(async () => {
  await closeTestEngines();
  for (const e of engines.splice(0)) await e.close();
  await closeCaches();
});

afterAll(() => rmSync(work, { recursive: true, force: true }));

function plan(fp: string, recipe: "pcm48" | "pcm16m" = "pcm48", channels = 2) {
  return mediaPcmPlan({ fingerprint: fp, recipe, channels });
}

function params(over: { [K in keyof PcmParams]?: PcmParams[K] | undefined } = {}): PcmParams {
  const fp = over.fingerprint ?? fakeFp2("a1");
  const recipe = over.recipe ?? "pcm48";
  const p = plan(fp, recipe);
  const out = { fingerprint: fp, recipe, layout: p.layout, decoderClass: p.decoderClass, key: p.key, asset: "a1", ...over } as Record<string, unknown>;
  for (const k of Object.keys(out)) if (out[k] === undefined) delete out[k];
  return out as unknown as PcmParams;
}

describe("the kind and the plan", () => {
  const kind = () => mediaPcmKind({ serverData: "/sd", projects: { onBranch: () => Effect.die(0) }, cache: () => undefined });

  test("background, cold, cpu, a batch of the fingerprint, identity by the cache key", () => {
    const k = kind();
    expect(k).toMatchObject({ kind: MEDIA_PCM, version: 1, family: "media", warm: false, defaultPriority: "background", qos: "background", rememberPoison: true, resources: ["cpu"], memory: BATCH_MEMORY });
    // Decision 23: never resumable (no checkpoint); a retry starts from sample 0.
    expect(k.resumable).toBeUndefined();
    expect(k.batch!.items(params())).toEqual([fakeFp2("a1")]);
    expect(k.dedupe!(params())).toBe(pcmDedupe(params()));
    expect(k.dedupe!(params())).toBe(JSON.stringify([MEDIA_PCM, plan(fakeFp2("a1")).key]));
    expect(k.dedupe!(params({ recipe: "pcm16m" }))).not.toBe(k.dedupe!(params()));
    const files = k.files as (p: PcmParams) => ReadonlyArray<{ name: string }>;
    expect(files(params()).map((f) => f.name)).toEqual(["in/manifest.json", "in/inputs.json", "in/inputs.local.json", "out/"]);
  });

  test("params are fin-media's PcmParams with one source and a key", () => {
    expect(validateJobParams(MEDIA_PCM, 1, params())).toMatchObject({ ok: true });
    expect(validateJobParams(MEDIA_PCM, 1, params({ asset: undefined }))).toMatchObject({ ok: false });
    expect(validateJobParams(MEDIA_PCM, 1, params({ key: "x" }))).toMatchObject({ ok: false });
    expect(validateJobParams(MEDIA_PCM, 1, { ...params(), recipe: "pcm8" })).toMatchObject({ ok: false });
    expect(validateJobParams(MEDIA_PCM, 1, { ...params({ recipe: "pcm16m" }), layout: "stereo" })).toMatchObject({ ok: false });
  });

  test("key_has_audio_version_and_decoder_class: the plan by codec and channels", () => {
    const v = mediaVersions();
    expect(v.audioVersion).toBeGreaterThanOrEqual(1);
    expect(v.recipes).toMatchObject({ pcm48: 1, pcm16m: 1 });
    // WAV (the probe names no codec) is symphonia's; a mono source stays mono for pcm48 only.
    expect(plan("fp")).toMatchObject({ decoder: "symphonia", decoderClass: "software", layout: "stereo" });
    expect(plan("fp", "pcm48", 1).layout).toBe("mono");
    expect(plan("fp", "pcm16m", 2).layout).toBe("mono");
    expect(mediaPcmPlan({ fingerprint: "fp", recipe: "pcm48", sourceCodec: "opus", channels: 2 })).toMatchObject({ decoder: "libopus" });
    expect(plan("fp").key).not.toBe(plan("fp", "pcm48", 1).key);
    expect(plan("fp").key).not.toBe(plan("fp2").key);
    expect(() => mediaPcmPlan({ fingerprint: "fp", recipe: "pcm48", sourceCodec: "ac3", channels: 2 })).toThrow(expect.objectContaining({ code: "CODEC_UNAVAILABLE" }));
  });

  test("registers with the media kinds when the cache deps are given", () => {
    const r = makeKindRegistry();
    registerMediaKinds(r, { serverData: "/sd", projects: { prepareMediaJob: () => Effect.die(0), dirOf: () => undefined, onBranch: () => Effect.die(0) }, proxy: { cache: () => undefined, report: () => undefined } });
    expect(r.kind(MEDIA_PCM)?.warm).toBe(false);
  });

  test("the assets of audio-track items, in first-use order", () => {
    const project = {
      timelines: [
        {
          tracks: [
            { kind: "video", items: [{ id: "i1", asset: "v1" }] },
            { kind: "audio", items: [{ id: "i2", asset: "s1" }, { id: "i3", asset: "s2" }, { id: "i4", asset: "s1" }] },
          ],
        },
      ],
    };
    expect(audioAssetsOf(project)).toEqual(["s1", "s2"]);
    expect(audioAssetsOf(project, new Set(["i3", "i1"]))).toEqual(["s2"]);
  });
});

const tx = (txId: string, baseRev: number, ops: unknown[]) => JSON.stringify({ txId, author: "test", branch: "main", baseRev, schemaVersion: SCHEMA_VERSION, ops });

/** A project with asset `a1` (fingerprint `fp`) on `path`. */
/** Each project's folder by id: its asset's stored path is relative to it. */
const dirs = new Map<string, string>();

async function project(serverData: string, fp: string, path = stereo, duration = "50"): Promise<Engine> {
  const dir = join(mkdtempSync(join(work, "proj-")), "p");
  const engine = await Engine.create(serverData, dir, "Pcm", "30");
  engines.push(engine);
  dirs.set(engine.projectId, dir);
  // Inside the project folder: granted whatever its made-up (or `testFaultFp`) fingerprint.
  await engine.commit(tx("t1", 0, [{ op: "asset.add", id: "$a1", location: projectLocation(inProject(dir, path)), duration, audio: { sampleRate: 48000, channels: 2 }, fingerprint: fp }]));
  return engine;
}

interface SetupOpts {
  /** Reused server data (a second engine over the same data); default a new one. */
  readonly serverData?: string;
  readonly cache?: MediaCache;
  /** The asset's duration in seconds (default `"50"`). */
  readonly duration?: string;
  /** The job engine's clock (a `testClock` moves it past a retry's backoff). */
  readonly clock?: Clock.Clock;
}

/** A real engine with the media kinds, the cache and the PCM service over one project. */
async function setup(fp = fakeFp2("a1"), opts: SetupOpts = {}) {
  const { serverData = realpathSync(mkdtempSync(join(work, "sd-"))), cache, duration = "50", clock } = opts;
  const engine = await project(serverData, fp, stereo, duration);
  const c = cache ?? (await openCache(serverData));
  const t = await engineOver(serverData, engine, c, clock);
  const registry = {
    ensure: () => Effect.void,
    resolveBranch: (_: string, b: string) => Effect.succeed(b),
    snapshot: (_: string, b: string) => Effect.tryPromise({ try: async () => JSON.parse(await engine.snapshot(b)) as { rev: number; project: unknown; generation: { incarnation: string; n: number } }, catch: toFinError }),
    dirOf: (id: string) => dirs.get(id) ?? work,
  };
  const pcm = makePcmService({ registry, engine: t.engine, cache: () => c });
  // The id the project gave asset `$a1`.
  const asset = Object.keys((JSON.parse(await engine.snapshot("main")) as { project: { assets: object } }).project.assets)[0]!;
  return { t, cache: c, engine, pcm, serverData, pid: engine.projectId, asset };
}

async function engineOver(serverData: string, engine: Engine, cache: MediaCache, clock?: Clock.Clock) {
  const projects = {
    onBranch: <A>(projectId: string, branch: string, f: (e: Engine, b: string, roots: string) => Promise<string>) =>
      projectId !== engine.projectId ? Effect.fail(toFinError(new Error("unknown project"))) : Effect.tryPromise({ try: async () => JSON.parse(await f(engine, branch, JSON.stringify(testRoots(dirs.get(projectId) ?? work)))) as A, catch: toFinError }),
    prepareMediaJob: () => Effect.die("unused"),
    dirOf: (id: string) => dirs.get(id) ?? work,
  };
  return testEngine({ serverData, ...(clock === undefined ? {} : { clock }), register: (r) => registerMediaKinds(r, { serverData, projects, proxy: { cache: () => cache, report: () => undefined } }) });
}

const run = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(e);

describe("the job and the RPC", () => {
  test("pcm48_chunks_and_meta: a feed is made, committed and served; the second ask is a cache hit", async () => {
    const { cache, pcm, pid, asset } = await setup();
    const a = await run(pcm.request(OWNER, { projectId: pid, asset }));
    expect(a).toMatchObject({ asset, recipe: "pcm48", state: "ready", key: plan(fakeFp2("a1")).key });
    const r = a.result as PcmResult;
    expect(r).toMatchObject({ key: a.key, recipe: "pcm48", layout: "stereo", frames: 2_400_000, chunks: 3, sourceRate: 48_000, sourceChannels: 2, decoder: { backend: "symphonia", class: "software" } });
    const meta = (await cache.lookup(a.key)) as EntryMeta;
    expect(meta).toMatchObject({ recipe: "pcm48", fingerprint: fakeFp2("a1"), decoderClass: "software", params: { rate: 48000, layout: "stereo", audioVersion: mediaVersions().audioVersion } });
    expect(meta.files.map((f) => [f.name, f.bytes])).toEqual([
      ["chunk-000000.f32", 8 << 20],
      ["chunk-000001.f32", 8 << 20],
      ["chunk-000002.f32", 302_848 * 8],
    ]);
    expect(await cache.projectsOf(a.key)).toEqual([pid]);
    expect(statSync(join(cache.entryDir(a.key)!, "chunk-000002.f32")).size).toBe(302_848 * 8);
    // A cache hit has no `result`, but its length and chunks (a browser reader needs them, 6F Task 14).
    expect(await run(pcm.request(OWNER, { projectId: pid, asset }))).toEqual({ asset, recipe: "pcm48", key: a.key, state: "ready", cached: true, job: null, frames: 2_400_000, chunks: 3 });
    expect(a).toMatchObject({ frames: 2_400_000, chunks: 3 });
    // An unknown asset, and a fingerprint that moved since the ask, are refused.
    expect((await Effect.runPromise(Effect.flip(pcm.request(OWNER, { projectId: pid, asset: "a404" })))).code).toBe("ASSET_NOT_FOUND");
  }, 180_000);

  test("pcm48_files_via_media_url: the chunk files are reachable through media.url for a principal reaching the project, NOT_FOUND otherwise (6F Task 14)", async () => {
    const { cache, pcm, pid, asset } = await setup();
    const a = await run(pcm.request(OWNER, { projectId: pid, asset }));
    const files = ((await cache.lookup(a.key)) as EntryMeta).files.map((f) => f.name);
    expect(files).toEqual(["chunk-000000.f32", "chunk-000001.f32", "chunk-000002.f32"]);
    const tokens = new CapTokens({ now: () => 7 });
    const deps = { cache: { cache, status: () => Effect.die("unused") } as unknown as MediaCacheService, tokens };
    const agentOf = (id: string, projects: Principal["projects"]): Principal => ({ kind: "agent", id, scopes: ["project.read"], projects, branches: "*", human: false });
    const reaching = agentOf("01agentpcmaaaaaaaaaaaaaaaa", [pid]);
    const elsewhere = agentOf("01agentpcmbbbbbbbbbbbbbbbb", ["01jpz000000000000000000009"]);
    const url = (p: Principal, file: string) => Effect.runPromise(mediaUrl(deps, p, { key: a.key, file }));
    const refusal = (p: Principal, file: string) => Effect.runPromise(Effect.flip(mediaUrl(deps, p, { key: a.key, file })));
    for (const file of files) {
      for (const p of [reaching, LOCAL]) {
        const got = await url(p, file);
        expect(got.url).toMatch(new RegExp(`^/media/cap/[A-Za-z0-9_-]{43}/${file.replace(".", "\\.")}$`));
        expect(tokens.resolve(got.url.split("/")[3]!)).toMatchObject({ kind: "entry", key: a.key, file, principal: { id: p.id } });
      }
      expect((await refusal(elsewhere, file)).code).toBe("NOT_FOUND");
    }
    // A chunk the entry does not list is the same NOT_FOUND (how a reader finds the end of a feed).
    expect((await refusal(reaching, "chunk-000003.f32")).code).toBe("NOT_FOUND");
  }, 180_000);

  test("same_key_dedupes", async () => {
    const { t, pid, asset } = await setup();
    const p = params({ asset, projectId: pid, branch: "main" });
    const [a, b] = await Promise.all([t.submit(MEDIA_PCM, p, { project: pid }), t.submit(MEDIA_PCM, p, { project: pid })]);
    expect(b.id).toBe(a.id);
    // The other recipe is another key, so another job.
    const c = await t.submit(MEDIA_PCM, params({ asset, projectId: pid, recipe: "pcm16m" }), { project: pid });
    expect(c.id).not.toBe(a.id);
    expect((await t.wait(a.id, 120_000)).state).toBe("succeeded");
    const done = await t.wait(c.id, 120_000);
    expect(done.state, JSON.stringify(done.error)).toBe("succeeded");
    expect(((done.result as { items: Record<string, PcmResult> }).items[fakeFp2("a1")])).toMatchObject({ recipe: "pcm16m", layout: "mono", frames: 800_000 });
  }, 180_000);

  test("daemon_death_retry_is_byte_identical", async () => {
    // Test builds of the worker wait 300 ms after each chunk for a `slow` fingerprint.
    const fp = testFaultFp("slow", "a1");
    const clean = await setup(fp);
    const want = await run(clean.pcm.request(OWNER, { projectId: clean.pid, asset: clean.asset }));
    const wantMeta = (await clean.cache.lookup(want.key)) as EntryMeta;

    const sd = realpathSync(mkdtempSync(join(work, "sd-")));
    const cache = await openCache(sd);
    const first = await setup(fp, { serverData: sd, cache });
    const p = params({ fingerprint: fp, asset: first.asset, projectId: first.pid, branch: "main" });
    expect(p.key).toBe(want.key);
    const v = await first.t.submit(MEDIA_PCM, p, { project: first.pid });
    await until(() => (first.t.engine.list({}).jobs.find((j) => j.id === v.id)?.progress?.done ?? 0) > 0, 60_000);
    await first.t.crash();
    // The restarted server retries the interrupted attempt (5C: not resumable, so from the
    // start, with an emptied `out/`); nothing is indexed until it succeeds.
    const second = await engineOver(sd, first.engine, cache);
    expect(second.jobs.get(v.id)?.state).not.toBe("succeeded");
    expect(await cache.lookup(p.key)).toBeNull();
    const again = await second.wait(v.id, 120_000);
    expect(again.state, JSON.stringify(again.error)).toBe("succeeded");
    expect(again.attempts).toBe(2);
    const meta = (await cache.lookup(p.key)) as EntryMeta;
    expect(meta.files).toEqual(wantMeta.files);
    expect({ ...meta, createdAt: 0 }).toEqual({ ...wantMeta, createdAt: 0 });
  }, 240_000);
});

describe("a worker that dies", () => {
  /** The entry's files of a clean run (another fingerprint: the chunks do not depend on it). */
  async function cleanFiles(): Promise<EntryMeta["files"]> {
    const clean = await setup(fakeFp2("clean"));
    const a = await run(clean.pcm.request(OWNER, { projectId: clean.pid, asset: clean.asset }));
    return ((await clean.cache.lookup(a.key)) as EntryMeta).files;
  }

  test("worker_death_retry_is_byte_identical: a crash mid-decode is retried from sample 0, not poisoned", async () => {
    const want = await cleanFiles();
    // Test builds of the worker abort after chunk 2 on the first attempt of a `crashOnce` fingerprint.
    const fp = testFaultFp("crashOnce", "a1");
    const clock = await testClock();
    try {
      const { t, cache, pcm, pid, asset } = await setup(fp, { clock: clock.clock });
      const p = params({ fingerprint: fp, asset, projectId: pid, branch: "main" });
      const { id } = await t.submit(MEDIA_PCM, p, { project: pid });
      // The retry's backoff passes on the test clock, not the wall's: two decodes are all the wait.
      const delays: number[] = [];
      const v = await waitThroughBackoff(t, clock, id, delays, JOB_WAIT_MS);
      expect(v.state, JSON.stringify(v.error)).toBe("succeeded");
      expect(delays).toEqual([backoffMs(1)]);
      expect(v.attempts).toBe(2);
      expect((v.result as { itemErrors?: unknown[] }).itemErrors ?? []).toEqual([]);
      expect(((await cache.lookup(p.key)) as EntryMeta).files).toEqual(want);
      // No poison is left: asking again (dedupe would answer a poisoned job) is a cache hit.
      expect(await run(pcm.request(OWNER, { projectId: pid, asset }))).toEqual({ asset, recipe: "pcm48", key: p.key, state: "ready", cached: true, job: null, frames: 2_400_000, chunks: 3 });
    } finally {
      await clock.close();
    }
  }, 240_000);

  test("an item acknowledged before the worker died is committed, not run again or poisoned", async () => {
    const want = await cleanFiles();
    // Aborts right after answering the item, on the first attempt.
    const fp = testFaultFp("crashAck", "a1");
    const { t, cache, pid, asset } = await setup(fp);
    const p = params({ fingerprint: fp, asset, projectId: pid, branch: "main" });
    const { id } = await t.submit(MEDIA_PCM, p, { project: pid });
    const v = await t.wait(id, JOB_WAIT_MS);
    expect(v.state, JSON.stringify(v.error)).toBe("succeeded");
    // Committed from the first attempt's output, never run again.
    expect(v.attempts).toBe(1);
    expect(((await cache.lookup(p.key)) as EntryMeta).files).toEqual(want);
  }, 240_000);

  test("a source that crashes every attempt is poisoned once the attempts are spent", async () => {
    const fp = testFaultFp("crashAlways", "a1");
    const clock = await testClock();
    try {
      const { t, pid, asset } = await setup(fp, { clock: clock.clock });
      const p = params({ fingerprint: fp, asset, projectId: pid, branch: "main" });
      const { id } = await t.submit(MEDIA_PCM, p, { project: pid });
      const delays: number[] = [];
      const v = await waitThroughBackoff(t, clock, id, delays, JOB_WAIT_MS);
      expect(v.state).toBe("failed");
      expect(delays).toEqual([backoffMs(1)]);
      expect(v.error?.code).toBe("POISON_ITEM");
      expect(v.attempts).toBe(2);
    } finally {
      await clock.close();
    }
  }, 240_000);
});

describe("sources past the limit", () => {
  test("an asset longer than 24 h is MEDIA_LIMIT before any job", async () => {
    const { t, pcm, pid, asset } = await setup(fakeFp2("long"), { duration: "86401" });
    const e = await Effect.runPromise(Effect.flip(pcm.request(OWNER, { projectId: pid, asset })));
    expect(e).toMatchObject({ code: "MEDIA_LIMIT", details: { limit: "maxSeconds" } });
    expect(t.engine.list({}).jobs.filter((j) => j.kind === MEDIA_PCM)).toEqual([]);
    // Exactly 24 h is planned.
    expect(mediaPcmPlan({ fingerprint: "fp", recipe: "pcm48", channels: 2, duration: "86400" }).key).toBe(plan("fp").key);
  }, 60_000);

  test("the stage skips a library file whose probe says it is longer than 24 h", () => {
    const s = pcm16mStage({ cache: () => undefined });
    expect(s.appliesTo(stageFile(mono, { kind: "media", duration: "86401", audio: { sampleRate: 44100, channels: 1 } }))).toBe(false);
    expect(s.appliesTo(stageFile(mono, { kind: "media", duration: "86400", audio: { sampleRate: 44100, channels: 1 } }))).toBe(true);
  });
});

/** A WAV as a library catalogue would hand it to the stage. */
function stageFile(path: string, probe: unknown): StageFile {
  return {
    library: "l1",
    fileId: 1,
    root: dirname(path),
    rel: { components: [Buffer.from(basename(path)).toString("base64")] },
    display: basename(path),
    expect: libraryExpect(path),
    hydrate: false,
    fp: fakeFp2("lib"),
    size: statSync(path).size,
    kind: "media",
    probe,
    storage: "local",
  } as StageFile;
}

describe("pcm16m_stage_registered_and_runs_after_probe", () => {
  const wavProbe = { kind: "media", duration: "1", audio: { sampleRate: 44100, channels: 1 } };

  test("it applies to library files with audio this machine decodes, after probe, at <recipe>.<RENDER>.<AUDIO>", () => {
    const s = pcm16mStage({ cache: () => undefined });
    const v = mediaVersions();
    expect(s).toMatchObject({ name: PCM16M_STAGE, jobKind: MEDIA_PCM, batch: 1, version: `${v.recipes.pcm16m}.${v.renderVersion}.${v.audioVersion}` });
    expect(s.dependsOn).toEqual(["probe"]);
    expect(s.appliesTo(stageFile(mono, wavProbe))).toBe(true);
    // Video only, not media, or a codec nothing here decodes: skipped.
    expect(s.appliesTo(stageFile(mono, { media: { video: { codec: "av1" } } }))).toBe(false);
    expect(s.appliesTo({ ...stageFile(mono, wavProbe), kind: "image" })).toBe(false);
    expect(s.appliesTo(stageFile(mono, { audio: { channels: 6 }, media: { audio: { codec: "ac3" } } }))).toBe(false);
    const p = s.params([stageFile(mono, wavProbe)], { library: "l1", pools: {} as never }) as PcmParams;
    expect(p).toMatchObject({ fingerprint: fakeFp2("lib"), recipe: "pcm16m", layout: "mono", decoderClass: "software", key: plan(fakeFp2("lib"), "pcm16m", 1).key });
    expect(p.file).toMatchObject({ library: "l1", root: dirname(mono), hydrate: false });
    expect(p.asset).toBeUndefined();
  });

  test("the stage runs for a library file: the entry is committed and isDone sees it", async () => {
    const { t, cache } = await setup();
    const s = pcm16mStage({ cache: () => cache });
    expect(await Effect.runPromise(s.isDone!(fakeFp2("lib")))).toBe(false);
    const p = s.params([stageFile(mono, wavProbe)], { library: "l1", pools: {} as never }) as PcmParams;
    const v: JobView = await t.runJob(MEDIA_PCM, p, { library: "l1" });
    expect(v.state, JSON.stringify(v.error)).toBe("succeeded");
    expect(((v.result as { items: Record<string, PcmResult> }).items[fakeFp2("lib")])?.frames).toBe(16_000);
    expect(await cache.projectsOf(p.key)).toEqual([]);
    expect(await Effect.runPromise(s.isDone!(fakeFp2("lib")))).toBe(true);
  }, 180_000);

  test("the media wiring registers it when the services start", () => {
    const stages: StageSpec[] = [];
    const engine = { submit: () => Effect.die(0), wait: () => Effect.die(0), get: () => Effect.die(0), onDone: () => () => {} };
    const media = mediaWiring({ cache: undefined } as unknown as MediaCacheService, { onDrop: () => {} }, () => {});
    const started = media.start(engine as never, { registerStage: (s: StageSpec) => stages.push(s), registry: { list: () => [], onRootsChanged: () => () => undefined } } as never, {} as never);
    expect(stages.map((s) => s.name)).toEqual([PCM16M_STAGE]);
    expect(started.pcm).toBeDefined();
  });
});

describe("first use", () => {
  test("first_use_submits_pcm48: an audio clip inserted in an open project → one media.pcm job", async () => {
    const sd = mkdtempSync(join(work, "reg-"));
    const submitted: Array<{ kind: string; params: PcmParams; priority?: string }> = [];
    const owners: unknown[] = [];
    const engine = {
      submit: (owner: unknown, req: { kind: string; params: unknown; priority?: string }) =>
        Effect.sync(() => {
          if (req.kind === MEDIA_CAPABILITIES) return { id: "caps", state: "queued" } as JobView;
          submitted.push(req as never);
          owners.push(owner);
          return { id: `j${submitted.length}`, state: "queued" } as JobView;
        }),
      wait: () => Effect.succeed([{ id: "caps", state: "succeeded", result: {} } as unknown as JobView]),
      get: () => Effect.die(0),
      onDone: () => () => {},
    };
    const media = mediaWiring({ cache: undefined } as unknown as MediaCacheService, { onDrop: () => {} }, () => {});
    const scope = Effect.runSync(Scope.make());
    try {
      const r = await Effect.runPromise(Scope.provide(scope)(makeProjectRegistry(sd, { onOpened: media.onOpened, onCommitted: media.onCommitted })));
      const { projectId } = await Effect.runPromise(r.create(join(sd, "p"), "Reg", "30"));
      media.start(engine as never, { registerStage: () => {}, registry: { list: () => [], onRootsChanged: () => () => undefined } } as never, r);
      const snap = (await Effect.runPromise(r.snapshot(projectId, "main"))) as { rev: number; project: { timelines: Array<{ id: string }> } };
      const timeline = snap.project.timelines[0]!.id;
      const commit = (txId: string, baseRev: number, ops: unknown[]) => Effect.runPromise(r.commit(projectId, { txId, author: "test", branch: "main", baseRev, schemaVersion: SCHEMA_VERSION, ops }));
      // An asset that is in the project but on no audio track: nothing yet.
      await commit("t1", snap.rev, [{ op: "asset.add", id: "$s1", location: projectLocation(inProject(join(sd, "p"), stereo)), duration: "50", audio: { sampleRate: 48000, channels: 2 }, fingerprint: fakeFp2("s1") }]);
      await new Promise((res) => setTimeout(res, 100));
      expect(submitted).toHaveLength(0);
      const s1 = Object.keys(((await Effect.runPromise(r.snapshot(projectId, "main"))) as { project: { assets: object } }).project.assets)[0]!;
      await commit("t2", snap.rev + 1, [
        { op: "track.add", id: "$tr", timeline, kind: "audio" },
        { op: "item.insert", id: "$i1", track: "$tr", at: "0", duration: "1", mode: "overwrite", kind: "clip", asset: s1, sourceIn: "0" },
      ]);
      await vi.waitFor(() => expect(submitted).toHaveLength(1), { timeout: 10_000 });
      expect(submitted[0]).toMatchObject({ kind: MEDIA_PCM, params: { recipe: "pcm48", fingerprint: fakeFp2("s1"), asset: s1, layout: "stereo", key: plan(fakeFp2("s1")).key, projectId, branch: "main" } });
      // The kind's background priority (no explicit one), owned by the server.
      expect(submitted[0]!.priority).toBeUndefined();
      expect(owners[0]).toEqual(MEDIA_SYSTEM_OWNER);
      // The same asset used again: asked for once this run.
      const tr = ((await Effect.runPromise(r.snapshot(projectId, "main"))) as { project: { timelines: Array<{ tracks: Array<{ id: string; kind: string }> }> } }).project.timelines[0]!.tracks.find((t) => t.kind === "audio")!.id;
      await commit("t3", snap.rev + 2, [{ op: "item.insert", id: "$i2", track: tr, at: "2", duration: "1", mode: "overwrite", kind: "clip", asset: s1, sourceIn: "0" }]);
      await new Promise((res) => setTimeout(res, 300));
      expect(submitted).toHaveLength(1);
    } finally {
      await Effect.runPromise(Scope.close(scope, Exit.void));
    }
  }, 60_000);
});

describe("a client request while the first use makes the feed", () => {
  /** Puts asset `asset` on a new audio track of `main`. */
  async function onAudioTrack(engine: Engine, asset: string): Promise<void> {
    const snap = JSON.parse(await engine.snapshot("main")) as { rev: number; project: { timelines: Array<{ id: string }> } };
    await engine.commit(
      tx("t2", snap.rev, [
        { op: "track.add", id: "$tr", timeline: snap.project.timelines[0]!.id, kind: "audio" },
        { op: "item.insert", id: "$i1", track: "$tr", at: "0", duration: "1", mode: "overwrite", kind: "clip", asset, sourceIn: "0" },
      ]),
    );
  }

  const SLOW_JOIN = testFaultFp("slow", "join");
  test("joins the background job: one job, one decode", async () => {
    // Test builds of the worker wait 300 ms after each chunk for a `slow` fingerprint.
    const { t, cache, engine, pcm, pid, asset } = await setup(SLOW_JOIN);
    await onAudioTrack(engine, asset);
    await pcm.used(pid);
    const jobs = () => t.engine.list({}).jobs.filter((j) => j.kind === MEDIA_PCM);
    expect(jobs().map((j) => j.owner)).toEqual([MEDIA_SYSTEM_OWNER]);
    // A running job is joined (a queued one would be taken over at normal priority).
    await until(() => jobs()[0]!.state === "running", 60_000);
    const key = plan(SLOW_JOIN).key;
    // Still being made by the server's own job: no job of the caller's is submitted.
    expect(await run(pcm.request(OWNER, { projectId: pid, asset, wait: false }))).toEqual({ asset, recipe: "pcm48", key, state: "making", cached: false, job: null });
    const a = await run(pcm.request(OWNER, { projectId: pid, asset }));
    expect(a).toMatchObject({ asset, key, state: "ready", result: { key, frames: 2_400_000 } });
    expect(jobs()).toHaveLength(1);
    expect(jobs()[0]!.state).toBe("succeeded");
    expect(await cache.projectsOf(key)).toEqual([pid]);
  }, 180_000);

  /** A PCM service over fakes: asset `a1` on an audio track; the server's job's state is `state()` when looked up. */
  function faked(onGet: (id: string) => JobView["state"], over: { failQueued?: (id: string) => JobView["state"]; waitTimesOut?: boolean; busy?: number } = {}) {
    const p = plan(fakeFp2("f"));
    const held = new Set<string>();
    const states = new Map<string, JobView["state"]>();
    const submitted: Array<{ owner: unknown; id: string; priority?: string }> = [];
    const failedQueued: string[] = [];
    const after: Array<[string, string | undefined]> = [];
    const view = (id: string): JobView => ({ id, state: states.get(id), result: { items: { [fakeFp2("f")]: { key: p.key, frames: 48_000 } } } }) as unknown as JobView;
    const engine = {
      submit: (owner: unknown, req: { priority?: string }) =>
        Effect.sync(() => {
          const id = `j${submitted.length + 1}`;
          submitted.push({ owner, id, ...(req.priority === undefined ? {} : { priority: req.priority }) });
          states.set(id, "queued");
          return view(id);
        }),
      get: (id: string) =>
        Effect.sync(() => {
          const s = onGet(id);
          states.set(id, s);
          if (s === "succeeded") held.add(p.key);
          return view(id);
        }),
      // A queued or running job succeeds once waited for.
      wait: (ids: string[], o: { timeoutMs: number }) =>
        over.waitTimesOut === true
          ? Effect.fail(finError("WAIT_TIMEOUT", `the jobs did not finish within ${o.timeoutMs} ms`, { jobs: ids, timeoutMs: o.timeoutMs }, "the jobs keep running"))
          : Effect.sync(() => {
              if (states.get(ids[0]!) === "queued" || states.get(ids[0]!) === "running") (states.set(ids[0]!, "succeeded"), held.add(p.key));
              return [view(ids[0]!)];
            }),
      promote: () => {},
      failQueued: (id: string) =>
        Effect.sync(() => {
          failedQueued.push(id);
          states.set(id, over.failQueued?.(id) ?? "failed");
          return view(id);
        }),
    };
    const cache = { lookup: async (k: string) => (held.has(k) ? ({ key: k } as unknown) : null), serve: async () => undefined } as unknown as MediaCache;
    const project = {
      assets: { a1: { kind: "media", location: projectLocation("a.wav"), fingerprint: fakeFp2("f"), duration: "1", audio: { channels: 2 } } },
      timelines: [{ tracks: [{ kind: "audio", items: [{ id: "i1", asset: "a1" }] }] }],
    };
    const branches: string[] = [];
    // `busy`: that many snapshots answer ENGINE_BUSY first (a long call has the project).
    let busy = over.busy ?? 0;
    const registry = { ensure: () => Effect.void, resolveBranch: (_: string, b: string) => Effect.succeed(b), snapshot: (_: string, b: string) => Effect.suspend(() => (busy > 0 ? (busy--, Effect.fail(finError("ENGINE_BUSY", "a long call has the project", { operation: "rebuild", sinceMs: 0 }))) : Effect.sync(() => (branches.push(b), { rev: 1, project })))), dirOf: () => "/p" };
    const pcm = makePcmService({ registry: registry as never, engine: engine as never, cache: () => cache, probe: async () => "{}", afterPcm48: (q, job) => void after.push([q.key, job]) });
    return { pcm, submitted, failedQueued, after, key: p.key, branches };
  }

  test("a first-use snapshot answered ENGINE_BUSY once is read again (NODE-3 review)", async () => {
    const f = faked(() => "running", { busy: 1 });
    await f.pcm.used("p1", ["i1"], "br7");
    expect(f.branches).toEqual(["br7"]);
    expect(f.submitted.map((s) => s.owner)).toEqual([MEDIA_SYSTEM_OWNER]);
  });

  test("a commit's items are looked up on the branch it wrote on (NODE-4)", async () => {
    const f = faked(() => "running");
    await f.pcm.used("p1", ["i1"], "br7");
    expect(f.branches).toEqual(["br7"]);
    expect(f.submitted.map((s) => s.owner)).toEqual([MEDIA_SYSTEM_OWNER]);
  });

  test("the background job ending between the cache lookup and the join: succeeded is the entry", async () => {
    const f = faked(() => "succeeded");
    await f.pcm.used("p1");
    expect(await run(f.pcm.request(OWNER, { projectId: "p1", asset: "a1" }))).toMatchObject({ key: f.key, state: "ready", result: { frames: 48_000 } });
    expect(f.submitted.map((s) => s.owner)).toEqual([MEDIA_SYSTEM_OWNER]);
  });

  test("a background job that failed: the caller's own job makes the feed", async () => {
    const f = faked((id) => (id === "j1" ? "failed" : "running"));
    await f.pcm.used("p1");
    expect(await run(f.pcm.request(OWNER, { projectId: "p1", asset: "a1" }))).toMatchObject({ key: f.key, state: "ready", job: "j2" });
    expect(f.submitted.map((s) => s.owner)).toEqual([MEDIA_SYSTEM_OWNER, OWNER]);
  });

  test("a background job still queued is taken over: the caller's job runs at normal, and the waveform follows it", async () => {
    const f = faked(() => "queued");
    await f.pcm.used("p1");
    expect(await run(f.pcm.request(OWNER, { projectId: "p1", asset: "a1" }))).toMatchObject({ key: f.key, state: "ready", job: "j2" });
    expect(f.failedQueued).toEqual(["j1"]);
    expect(f.submitted).toEqual([{ owner: MEDIA_SYSTEM_OWNER, id: "j1" }, { owner: OWNER, id: "j2", priority: "normal" }]);
    expect(f.after).toEqual([[f.key, "j1"], [f.key, "j2"]]);
  });

  test("a queued background job that starts before it is taken over is joined", async () => {
    const f = faked(() => "queued", { failQueued: () => "running" });
    await f.pcm.used("p1");
    expect(await run(f.pcm.request(OWNER, { projectId: "p1", asset: "a1" }))).toMatchObject({ key: f.key, state: "ready", result: { frames: 48_000 } });
    expect(f.submitted.map((s) => s.owner)).toEqual([MEDIA_SYSTEM_OWNER]);
    expect(f.after).toEqual([[f.key, "j1"]]);
  });

  test("a joined job that outlasts the wait: WAIT_TIMEOUT naming no job, ask again", async () => {
    const f = faked(() => "running", { waitTimesOut: true });
    await f.pcm.used("p1");
    const e = await Effect.runPromise(Effect.flip(f.pcm.request(OWNER, { projectId: "p1", asset: "a1" })));
    expect(e).toMatchObject({ code: "WAIT_TIMEOUT", details: { timeoutMs: PCM_WAIT_MS }, fix: "the feed is still being made: ask for it again" });
    expect(e.details).not.toHaveProperty("job");
    expect(e.details).not.toHaveProperty("jobs");
    expect(f.submitted).toHaveLength(1);
  });
});

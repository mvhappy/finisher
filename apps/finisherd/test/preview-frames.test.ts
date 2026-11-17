// `media.previewFrames` (6F plan Task 19, Decision 22; spec §12): the server half of the preview's
// scrub fallback. The RPC plans each frame from the plan `eval.frame` answers (key: the plan hash,
// the render selection, the size and the plan's assets' fingerprints), answers cached frames at
// once, waits for the capability answer (the adapter pin, spec §5.2) before it submits, and the
// kind commits each frame as its own `preview` cache entry, fetched with `media.url`. Unit cases
// run on fakes; the cache and URL cases run the real worker on SwiftShader/lavapipe
// (`FIN_GPU=software`; a host without an adapter skips unless `FIN_REQUIRE_GPU=1`).
import { mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, JobView, Principal } from "@finisher/contracts";
import type { PreviewFramesParams } from "@finisher/core-types";
import { Engine, type MediaCache, mediaPreviewFramesPlan } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterAll, afterEach, beforeAll, describe, expect, test } from "vitest";
import { toFinError } from "../src/errors.ts";
import { registerMediaKinds } from "../src/jobs/kinds/media.look.ts";
import { MEDIA_PREVIEW_FRAMES, previewFramesDedupe } from "../src/jobs/kinds/media.previewFrames.ts";
import type { MediaCacheService } from "../src/media/cache.ts";
import { CapTokens, mediaUrl } from "../src/media/cap-tokens.ts";
import { mediaCapabilities, pinFirst } from "../src/media/caps.ts";
import { evalFrameVia, makePreviewFramesService, PREVIEW_MAX_TIMES, type PreviewFramesAnswer } from "../src/media/preview-frames.ts";
import type { ProjectRegistryShape } from "../src/projects.ts";
import { closeTestEngines, testEngine } from "./support/jobs.ts";
import { lookProject, makeAv1Fixture } from "./support/media.ts";
import { closeCaches, openCache } from "./support/media-caches.ts";

const GPU_REQUIRED = process.env.FIN_REQUIRE_GPU === "1";
const OWNER = { kind: "local", id: "local" } as const;

const run = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(e);
const fail = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(Effect.flip(e));

/** A plan as `eval.frame` would answer it: no layers, a 1080p timeline, at `t`. */
const planJson = (t: string) => JSON.stringify({ timeline: "tl1", t, resolution: { width: 1920, height: 1080 }, layers: [] });

const SNAPSHOT = {
  rev: 3,
  project: {
    assets: { a1: { id: "a1", fingerprint: "fp-a1" } },
    timelines: [{ id: "tl1", tracks: [{ items: [{ start: "0", duration: "2" }] }] }],
  },
};

/** The RPC over fakes: what it submits, in what order it asked, and an in-memory cache the fake job fills. */
function fakes() {
  const order: string[] = [];
  const submitted: PreviewFramesParams[] = [];
  const made = new Map<string, string>();
  const job = { id: "j1", state: "succeeded", result: { frames: [] } } as unknown as JobView;
  const engine = {
    submit: (_o: unknown, spec: { kind: string; params: unknown }) =>
      Effect.sync(() => {
        order.push(spec.kind);
        const p = spec.params as PreviewFramesParams;
        submitted.push(p);
        // The job makes each planned entry (the plan is a pure function of these inputs).
        for (const at of p.at) {
          const planned = mediaPreviewFramesPlan({ at, planJson: planJson(String(at)), assets: { a1: "fp-a1" }, maxSide: p.maxSide, ...(p.layers == null ? {} : { layers: [...p.layers] }) });
          made.set(planned.key, planned.file);
        }
        return job;
      }),
    wait: () => Effect.succeed([job]),
    get: () => Effect.succeed(job),
  };
  const cache = {
    lookup: async (key: string) => (made.has(key) ? { key, files: [{ name: made.get(key), bytes: 1, blake3: "0".repeat(64) }] } : null),
    serve: async () => true,
  } as unknown as MediaCache;
  const registry = {
    ensure: () => Effect.void,
    resolveBranch: (_: string, b: string) => Effect.succeed(b),
    snapshot: () => Effect.succeed(SNAPSHOT),
  };
  const evalFrame = (_p: string, _b: string, _tl: string, at: string) => Effect.succeed(planJson(at));
  const capabilities = () => Effect.sync(() => (order.push("caps"), {}));
  const service = makePreviewFramesService({ registry, evalFrame, engine, capabilities, cache: () => cache });
  const ask = (over: Record<string, unknown> = {}) => service.request(OWNER, { projectId: "p1", timeline: "tl1", at: ["0", "1/2"], ...over });
  return { order, submitted, ask, made };
}

describe("the RPC on fakes", () => {
  test("at_most_8_times", async () => {
    const f = fakes();
    const nine = Array.from({ length: PREVIEW_MAX_TIMES + 1 }, (_, i) => `${i}/10`);
    const e = await fail(f.ask({ at: nine }));
    expect(e).toMatchObject({ code: "INVALID_RANGE", details: { field: "at", max: 8 } });
    expect(f.submitted).toEqual([]);
    const done = await run(f.ask({ at: nine.slice(0, 8) }));
    expect(done.frames).toHaveLength(8);
    expect(f.submitted[0]?.at).toHaveLength(8);
    // The side too: 960 at most, 640 by default.
    expect(await fail(f.ask({ maxSide: 961 }))).toMatchObject({ code: "INVALID_RANGE", details: { field: "maxSide" } });
    expect((await run(f.ask({ at: ["1"] }))).frames[0]).toMatchObject({ width: 640, height: 360 });
    expect((await run(f.ask({ at: ["1"], maxSide: 960 }))).frames[0]).toMatchObject({ width: 960, height: 540 });
  });

  test("full_and_layer_subset_keys_differ", async () => {
    const f = fakes();
    const full = await run(f.ask({ at: ["1"] }));
    const layer = await run(f.ask({ at: ["1"], layers: ["c1"] }));
    expect(full.frames[0]!.plan).toBe(layer.frames[0]!.plan);
    expect(full.frames[0]!.key).not.toBe(layer.frames[0]!.key);
    expect(f.submitted).toHaveLength(2);
    expect(f.submitted[1]?.layers).toEqual(["c1"]);
    expect(previewFramesDedupe(f.submitted[0]!)).not.toBe(previewFramesDedupe(f.submitted[1]!));
  });

  test("different_subsets_keys_differ", async () => {
    const f = fakes();
    const keys = [];
    for (const layers of [["c1"], ["c2"], ["c1", "c2"]]) keys.push((await run(f.ask({ at: ["1"], layers }))).frames[0]!.key);
    expect(new Set(keys).size).toBe(3);
  });

  test("subset_order_and_duplicates_normalised", async () => {
    const f = fakes();
    const a = await run(f.ask({ at: ["1"], layers: ["c2", "c1", "c2"] }));
    expect(f.submitted[0]?.layers).toEqual(["c1", "c2"]);
    expect(a.frames[0]).toMatchObject({ cached: false });
    // The same selection spelt otherwise is the same entry: answered from the cache, no job.
    const b = await run(f.ask({ at: ["1"], layers: ["c1", "c2"] }));
    expect(b.frames[0]).toMatchObject({ key: a.frames[0]!.key, file: a.frames[0]!.file, cached: true });
    expect(f.submitted).toHaveLength(1);
    expect(await fail(f.ask({ layers: [] }))).toMatchObject({ code: "INVALID_RANGE", details: { field: "layers" } });
  });

  test("waits_for_the_adapter_pin", async () => {
    const before = process.env.FIN_GPU;
    try {
      for (const [gpuEnv, want] of [
        [undefined, ["caps", MEDIA_PREVIEW_FRAMES]],
        ["dx12", ["caps", MEDIA_PREVIEW_FRAMES]],
        [" Software ", [MEDIA_PREVIEW_FRAMES]],
      ] as const) {
        if (gpuEnv === undefined) delete process.env.FIN_GPU;
        else process.env.FIN_GPU = gpuEnv;
        const f = fakes();
        await run(f.ask());
        expect(f.order, String(gpuEnv)).toEqual(want);
        expect(pinFirst(), String(gpuEnv)).toBe(want.length === 2);
        // Frames the cache holds need no GPU: no wait, no job.
        await run(f.ask());
        expect(f.order, String(gpuEnv)).toEqual(want);
      }
    } finally {
      if (before === undefined) delete process.env.FIN_GPU;
      else process.env.FIN_GPU = before;
    }
  });
});

let work: string;
let media: string;
const engines: Engine[] = [];

beforeAll(() => {
  process.env.FIN_GPU ??= "software";
  work = realpathSync(mkdtempSync(join(tmpdir(), "fin-preview-")));
  media = join(work, "clip.mp4");
  makeAv1Fixture(media, 12);
}, 600_000);

afterEach(async () => {
  await closeTestEngines();
  for (const e of engines.splice(0)) await e.close();
  await closeCaches();
});

afterAll(() => rmSync(work, { recursive: true, force: true }));

/** One project (`lookProject`: a1 on t1 for 0–0.4 s), the cache, the media kinds and the service; submits counted. */
async function setup() {
  const serverData = realpathSync(mkdtempSync(join(work, "sd-")));
  const p = await lookProject(serverData, join(realpathSync(mkdtempSync(join(work, "proj-"))), "p"), media);
  engines.push(p.engine);
  const pid = p.engine.projectId;
  const cache = await openCache(serverData);
  const unknown = () => Effect.fail(toFinError(new Error("unknown project")));
  const projects: Pick<ProjectRegistryShape, "prepareMediaJob" | "dirOf" | "onBranch"> = {
    onBranch: <A>(projectId: string, branch: string, f: (e: Engine, b: string) => Promise<string>) =>
      projectId !== pid ? unknown() : Effect.tryPromise({ try: async () => JSON.parse(await f(p.engine, branch)) as A, catch: toFinError }),
    prepareMediaJob: (projectId, branch, timeline, at, inputDir, fontCache, paramsJson) =>
      projectId !== pid
        ? unknown()
        : Effect.tryPromise({ try: async () => JSON.parse(await p.engine.prepareMediaJob(branch, timeline, [...at], inputDir, { fontCache: fontCache ?? null, ...(paramsJson === undefined ? {} : { paramsJson }) })), catch: toFinError }),
    dirOf: (projectId) => (projectId === pid ? p.dir : undefined),
  };
  let caps: ReturnType<typeof mediaCapabilities> | undefined;
  const t = await testEngine({ serverData, register: (r) => registerMediaKinds(r, { serverData, projects, proxy: { cache: () => cache, report: () => caps?.current() } }) });
  caps = mediaCapabilities({ engine: t.engine });
  let submits = 0;
  // The engine is a class instance: its methods are bound here, not spread.
  const engine = { submit: (...a: Parameters<typeof t.engine.submit>) => (submits++, t.engine.submit(...a)), wait: (...a: Parameters<typeof t.engine.wait>) => t.engine.wait(...a) };
  const registry = {
    ensure: () => Effect.void,
    resolveBranch: (_: string, b: string) => Effect.succeed(b),
    snapshot: (_: string, b: string) => Effect.tryPromise({ try: async () => JSON.parse(await p.engine.snapshot(b)) as { rev: number; project: unknown }, catch: toFinError }),
  };
  const service = makePreviewFramesService({ registry, evalFrame: evalFrameVia(projects.onBranch), engine, capabilities: caps, cache: () => cache });
  const ask = (over: Record<string, unknown> = {}) => Effect.runPromise(Effect.result(service.request(OWNER, { projectId: pid, timeline: "tl1", at: ["0", "1/10"], ...over })));
  return { p, pid, cache, ask, submits: () => submits };
}

/** The answer, or `undefined` (the test stops) on a host without a GPU adapter. */
function answerOf(r: Awaited<ReturnType<Awaited<ReturnType<typeof setup>>["ask"]>>): PreviewFramesAnswer | undefined {
  if (r._tag === "Failure") {
    if (r.failure.code === "GPU_UNAVAILABLE" && !GPU_REQUIRED) {
      console.warn("media.previewFrames: no GPU adapter here; set FIN_REQUIRE_GPU=1 to fail instead");
      return undefined;
    }
    throw new Error(JSON.stringify(r.failure));
  }
  return r.success;
}

const tx = (txId: string, baseRev: number, ops: unknown[]) => JSON.stringify({ txId, author: "test", branch: "main", baseRev, schemaVersion: 2, ops });

describe("the job and the cache", () => {
  test("preview_frames_cached_by_plan_hash", async () => {
    const s = await setup();
    const first = answerOf(await s.ask());
    if (first === undefined) return;
    expect(s.submits()).toBe(1);
    expect(first.frames.map((f) => f.cached)).toEqual([false, false]);
    for (const f of first.frames) {
      // `lookProject`'s timeline is a new project's: portrait 1080 × 1920, fitted to 360 × 640.
      expect(f).toMatchObject({ width: 360, height: 640 });
      expect(f.file).toBe(`${f.at.replace("/", "_")}${f.at.includes("/") ? "" : "_1"}-360x640-${f.plan.slice(0, 8)}.webp`);
      const meta = await s.cache.lookup(f.key);
      expect(meta).toMatchObject({ recipe: "preview", recipeVersion: 1, fingerprint: f.plan, files: [{ name: f.file }] });
    }
    // A commit that changes no plan at these times (an asset nothing uses): a new rev, the same
    // plans, so the same entries, answered from the cache without a job.
    await s.p.engine.commit(tx("t2", 1, [{ op: "asset.add", id: "$a9", path: "media/other.mp4", duration: "1", video: { width: 160, height: 90, rate: "30" }, fingerprint: "fp-a9" }]));
    const again = answerOf(await s.ask());
    expect(again!.rev).toBeGreaterThan(first.rev);
    expect(again!.frames.map((f) => [f.key, f.cached])).toEqual(first.frames.map((f) => [f.key, true]));
    expect(s.submits()).toBe(1);
    // Another time is another plan: a job for it alone.
    const later = answerOf(await s.ask({ at: ["0", "1/5"] }));
    expect(later!.frames.map((f) => f.cached)).toEqual([true, false]);
    expect(s.submits()).toBe(2);
  }, 300_000);

  test("preview_frames_files_via_media_url", async () => {
    const s = await setup();
    const made = answerOf(await s.ask({ at: ["1/10"] }));
    if (made === undefined) return;
    const f = made.frames[0]!;
    const deps = { cache: { cache: s.cache } as unknown as MediaCacheService, tokens: new CapTokens() };
    const reader: Principal = { kind: "agent", id: "01agentpppppppppppppppppppp", scopes: ["project.read"], projects: [s.pid], branches: "*", human: false };
    const got = await run(mediaUrl(deps, reader, { key: f.key, file: f.file }));
    expect(got.url).toBe(`/media/cap/${got.url.split("/")[3]}/${f.file}`);
    const head = await s.cache.readFile(f.key, f.file, 0, 16);
    expect(head?.subarray(0, 4).toString("latin1")).toBe("RIFF");
    expect(head?.subarray(8, 16).toString("latin1")).toBe("WEBPVP8L");
    // Another project's principal does not reach the entry; nor does a file it does not list.
    const other: Principal = { ...reader, projects: ["01otherprojectxxxxxxxxxxxx"] };
    expect(await fail(mediaUrl(deps, other, { key: f.key, file: f.file }))).toMatchObject({ code: "NOT_FOUND" });
    expect(await fail(mediaUrl(deps, reader, { key: f.key, file: "meta.json" }))).toMatchObject({ code: "NOT_FOUND" });
  }, 300_000);
});

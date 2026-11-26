// `media.previewFrames` (6F plan Task 19, Decision 22; spec §12): the server half of the preview's
// scrub fallback. The RPC plans each frame from the plan `eval.frame` answers (key: the plan hash,
// the render selection, the size and the plan's assets' fingerprints), answers cached frames at
// once, waits for the capability answer (the adapter pin, spec §5.2) before it submits, and the
// kind commits each frame as its own `preview` cache entry, fetched with `media.url`. Unit cases
// run on fakes; the cache and URL cases run the real worker on SwiftShader/lavapipe
// (`FIN_GPU=software` by default on Linux; elsewhere the platform's adapter; a host without an
// adapter skips unless `FIN_REQUIRE_GPU=1`).
import { mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, JobView, Principal } from "@finisher/contracts";
import { type PreviewFramesParams, SCHEMA_VERSION, type TemplateChecked } from "@finisher/core-types";
import { Engine, type MediaCache, mediaPreviewFramesPlan } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterAll, afterEach, beforeAll, describe, expect, test, vi } from "vitest";
import { finError, toFinError } from "../src/errors.ts";
import { registerMediaKinds } from "../src/jobs/kinds/media.register.ts";
import { MEDIA_PREVIEW_FRAMES, mediaPreviewFramesKind, previewFramesDedupe } from "../src/jobs/kinds/media.previewFrames.ts";
import type { MediaCacheService } from "../src/media/cache.ts";
import { CapTokens, mediaUrl } from "../src/media/cap-tokens.ts";
import { mediaCapabilities, pinFirst } from "../src/media/caps.ts";
import { makePreviewRetry, type PreviewRetry } from "../src/media/preview-retry.ts";
import { evalFrameVia, makePreviewFramesService, PREVIEW_MAX_TIMES, type PreviewFramesAnswer } from "../src/media/preview-frames.ts";
import type { ProjectRegistryShape } from "../src/projects.ts";
import { closeTestEngines, testEngine } from "./support/jobs.ts";
import { fakeFp2, lookProject, makeAv1Fixture, projectLocation } from "./support/media.ts";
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
    assets: { a1: { id: "a1", fingerprint: fakeFp2("a1") } },
    timelines: [{ id: "tl1", tracks: [{ items: [{ start: "0", duration: "2" }] }] }],
  },
};

/** How a fake job ends: its view after `wait`, the `wait`'s own failure, or a job that leaves no entry. */
interface FakeJob {
  readonly ends?: (n: number) => Partial<JobView> | undefined;
  readonly waitFails?: FinError;
  readonly makesNothing?: boolean;
  readonly noCache?: boolean;
  /** The service's whole wait (`waitMs`). */
  readonly waitMs?: number;
  /** The retry markers the RPC reads, and the passes they wait for (#238 review B1, F5). */
  readonly retry?: PreviewRetry;
  /** Runs at each submit (a clock that moves while a job is prepared). */
  readonly onSubmit?: () => void;
}

/** What a fake job reports for each frame it drew. */
const COST = { bytes: 100, renderMicros: 7 };

/** The RPC over fakes: what it submits, in what order it asked, and an in-memory cache the fake job fills. */
function fakes(fake: FakeJob = {}) {
  const order: string[] = [];
  const submitted: PreviewFramesParams[] = [];
  const made = new Map<string, string>();
  const waits: Array<number | undefined> = [];
  let jobs = 0;
  let job = { id: "j1", state: "succeeded", result: { frames: [] } } as unknown as JobView;
  const engine = {
    submit: (_o: unknown, spec: { kind: string; params: unknown }) =>
      Effect.sync(() => {
        order.push(spec.kind);
        const p = spec.params as PreviewFramesParams;
        submitted.push(p);
        jobs += 1;
        fake.onSubmit?.();
        // The job's frames (the plan is a pure function of these inputs), each with its cost.
        const planned = p.at.map((at) => mediaPreviewFramesPlan({ at, planJson: planJson(String(at)), assets: { a1: fakeFp2("a1") }, maxSide: p.maxSide, ...(p.layers == null ? {} : { layers: [...p.layers] }) }));
        job = { id: `j${jobs}`, state: "succeeded", result: { frames: planned.map((f) => ({ key: f.key, ...COST })) }, ...fake.ends?.(jobs) } as unknown as JobView;
        if (fake.makesNothing === true || job.state !== "succeeded") return { ...job, state: "queued" } as JobView;
        for (const f of planned) made.set(f.key, f.file);
        return job;
      }),
    wait: (_ids: unknown, opts?: { timeoutMs?: number }) => (waits.push(opts?.timeoutMs), fake.waitFails === undefined ? Effect.succeed([job]) : Effect.fail(fake.waitFails)),
    get: () => Effect.succeed(job),
  };
  const cache = {
    lookup: async (key: string) => (made.has(key) ? { key, files: [{ name: made.get(key), bytes: 1, blake3: "0".repeat(64) }] } : null),
    serve: async () => true,
    discard: async (key: string) => (made.delete(key) ? "removed" : "absent"),
  } as unknown as MediaCache;
  const registry = {
    ensure: () => Effect.void,
    resolveBranch: (_: string, b: string) => Effect.succeed(b),
    snapshot: () => Effect.succeed({ ...SNAPSHOT, generation: { incarnation: "i", n: 0 } }),
  };
  const evalFrame = (_p: string, _b: string, _tl: string, at: string) => Effect.succeed(planJson(at));
  const capabilities = () => Effect.sync(() => (order.push("caps"), {}));
  const service = makePreviewFramesService({ registry, evalFrame, engine, capabilities, cache: () => (fake.noCache === true ? undefined : cache), ...(fake.waitMs === undefined ? {} : { waitMs: fake.waitMs }), ...(fake.retry === undefined ? {} : { retry: fake.retry }) });
  const ask = (over: Record<string, unknown> = {}) => service.request(OWNER, { projectId: "p1", timeline: "tl1", at: ["0", "1/2"], ...over });
  return { order, submitted, ask, made, waits, jobs: () => jobs };
}

describe("the RPC on fakes", () => {
  test("the plan's own refusals of a request field are INVALID_REQUEST {field}, as the RPC names it (#254)", () => {
    const refusal = (over: Record<string, unknown>) => {
      try {
        mediaPreviewFramesPlan({ at: "0", planJson: planJson("0"), assets: { a1: "fp-a1" }, maxSide: 64, ...over } as never);
      } catch (e) {
        return toFinError(e);
      }
      return undefined;
    };
    for (const [over, field] of [
      [{ maxSide: 0 }, "maxSide"],
      [{ at: "-1" }, "at"],
      [{ layers: ["x".repeat(129)] }, "layers"],
    ] as const) {
      const e = refusal(over);
      expect(e).toMatchObject({ code: "INVALID_REQUEST", details: { field } });
      expect(e?.message.startsWith(`media.previewFrames: ${field}: `)).toBe(true);
      expect(e?.fix).toBeTruthy();
    }
  });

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
    expect(a.frames[0]).toMatchObject({ cached: false, ...COST });
    // The same selection spelt otherwise is the same entry: answered from the cache, no job (so
    // no cost of its own).
    const b = await run(f.ask({ at: ["1"], layers: ["c1", "c2"] }));
    expect(b.frames[0]).toMatchObject({ key: a.frames[0]!.key, file: a.frames[0]!.file, cached: true });
    expect(b.frames[0]).not.toHaveProperty("bytes");
    expect(b.frames[0]).not.toHaveProperty("renderMicros");
    expect(f.submitted).toHaveLength(1);
    expect(await fail(f.ask({ layers: [] }))).toMatchObject({ code: "INVALID_RANGE", details: { field: "layers" } });
  });

  test("a branch that moved before the job's prepare is planned again once, then retryable", async () => {
    // `prepare` snapshots the head it finds: a commit between the RPC's snapshot and it makes the
    // worker's plan or key another than the RPC's (`PLAN_MISMATCH`), as an edit during a scrub does.
    const movedOnce = fakes({ ends: (n) => (n === 1 ? { state: "failed", error: { code: "PLAN_MISMATCH", message: "moved", details: { reason: "cacheKey" } } } : undefined) } as FakeJob);
    const done = await run(movedOnce.ask({ at: ["1"] }));
    expect(movedOnce.jobs()).toBe(2);
    expect(done.frames[0]).toMatchObject({ cached: false });
    const movedTwice = fakes({ ends: () => ({ state: "failed", error: { code: "PLAN_MISMATCH", message: "moved", details: { reason: "hash" } } }) } as FakeJob);
    expect(await fail(movedTwice.ask({ at: ["1"] }))).toMatchObject({ code: "PLAN_MISMATCH", details: { reason: "hash", retryable: true } });
    expect(movedTwice.jobs()).toBe(2);
    // The re-plan waits within the first attempt's deadline, not a fresh one: a submit that takes
    // 4 s of a 10 s wait leaves 6 s for the first job and 2 s for the second.
    let clock = 1_000_000;
    const now = vi.spyOn(Date, "now").mockImplementation(() => clock);
    try {
      const slow = fakes({
        waitMs: 10_000,
        onSubmit: () => {
          clock += 4_000;
        },
        ends: (n) => (n === 1 ? { state: "failed", error: { code: "PLAN_MISMATCH", message: "moved", details: { reason: "hash" } } } : undefined),
      } as FakeJob);
      await run(slow.ask({ at: ["1"] }));
      expect(slow.waits).toEqual([6_000, 2_000]);
    } finally {
      now.mockRestore();
    }
    // Any other failure is the job's, answered as it came, never retried.
    const gpu = fakes({ ends: () => ({ state: "failed", error: { code: "GPU_UNAVAILABLE", message: "no adapter", details: { reason: "noAdapter" } } }) } as FakeJob);
    expect(await fail(gpu.ask({ at: ["1"] }))).toMatchObject({ code: "GPU_UNAVAILABLE" });
    expect(gpu.jobs()).toBe(1);
    // A job that ended without an error of its own is `JOB_FAILED` with its state.
    const cancelled = fakes({ ends: () => ({ state: "cancelled" }) } as FakeJob);
    expect(await fail(cancelled.ask({ at: ["1"] }))).toMatchObject({ code: "JOB_FAILED", details: { state: "cancelled" } });
  });

  test("the failure paths: a wait that times out, no cache, a job that left no entry", async () => {
    const slow = fakes({ waitFails: finError("WAIT_TIMEOUT", "not yet", { timeoutMs: 1 }) });
    const e = await fail(slow.ask({ at: ["1"] }));
    expect(e).toMatchObject({ code: "WAIT_TIMEOUT", details: { job: "j1" } });
    expect(e.fix).toMatch(/ask again/);
    expect(await fail(fakes({ noCache: true }).ask({ at: ["1"] }))).toMatchObject({ code: "CACHE_IO", details: { reason: "io" } });
    expect(await fail(fakes({ makesNothing: true }).ask({ at: ["1"] }))).toMatchObject({ code: "JOB_FAILED", details: { job: "j1" } });
  });

  test("times, timelines and ids are checked before anything is drawn", async () => {
    const f = fakes();
    expect(await fail(f.ask({ at: ["half"] }))).toMatchObject({ code: "INVALID_TIME", details: { field: "at", value: "half" } });
    expect(await fail(f.ask({ timeline: "tl9" }))).toMatchObject({ code: "NOT_FOUND", details: { kind: "timeline", id: "tl9", known: ["tl1"] } });
    expect(await fail(f.ask({ at: ["5/2"] }))).toMatchObject({ code: "INVALID_RANGE", details: { field: "at", at: "5/2", duration: "2" } });
    expect(await fail(f.ask({ at: ["-1"] }))).toMatchObject({ code: "INVALID_RANGE", details: { field: "at" } });
    expect(await fail(f.ask({ layers: ["x".repeat(129)] }))).toMatchObject({ code: "INVALID_RANGE", details: { field: "layers", bytes: 129, max: 128 } });
    expect(await fail(f.ask({ layers: ["é".repeat(65)] }))).toMatchObject({ code: "INVALID_RANGE", details: { field: "layers", bytes: 130 } });
    expect((await run(f.ask({ at: ["1"], layers: ["x".repeat(128)] }))).frames).toHaveLength(1);
    expect(f.submitted).toHaveLength(1);
  });

  test("the kind commits only the entries it asked for", async () => {
    const committed: string[] = [];
    const cache = { commit: async (_out: string, key: string) => (committed.push(key), {}) } as unknown as MediaCache;
    const kind = mediaPreviewFramesKind({ serverData: "/sd", projects: { prepareMediaJob: () => Effect.die(0) }, cache: () => cache });
    const keys = ["a".repeat(64), "b".repeat(64)];
    const params = { timeline: "tl1", at: ["0", "1"], maxSide: 640, keys, planSamples: [], projectId: "p1" } as unknown as PreviewFramesParams;
    const ctx = (frames: Array<{ key: string }>) => ({ job: { id: "j1", params }, result: { frames }, extra: undefined, rerun: false, items: new Map() }) as never;
    const other = await Effect.runPromise(Effect.flip(kind.onSucceeded!(ctx([{ key: keys[0]! }, { key: "c".repeat(64) }]))));
    expect(other).toMatchObject({ code: "JOB_FAILED" });
    const fewer = await Effect.runPromise(Effect.flip(kind.onSucceeded!(ctx([{ key: keys[0]! }]))));
    expect(fewer).toMatchObject({ code: "JOB_FAILED" });
    expect(committed).toEqual([]);
    await Effect.runPromise(kind.onSucceeded!(ctx(keys.map((key) => ({ key })))) as Effect.Effect<unknown, FinError>);
    expect(committed).toEqual(keys);
  });

  test("a frame whose template waits for a check is committed, then marked; any other's mark is cleared (#238 review B1, F3)", async () => {
    const events: string[] = [];
    const cache = { commit: async (_out: string, key: string) => (events.push(`commit ${key}`), {}) } as unknown as MediaCache;
    const previewRetry = { settle: async (key: string, mark: unknown) => void events.push(`settle ${key} ${JSON.stringify(mark ?? null)}`) };
    const kind = mediaPreviewFramesKind({ serverData: "/sd", projects: { prepareMediaJob: () => Effect.die(0) }, cache: () => cache, previewRetry });
    const keys = ["a".repeat(64), "b".repeat(64)];
    const params = { timeline: "tl1", at: ["0", "1"], maxSide: 640, keys, planSamples: [], projectId: "p1" } as unknown as PreviewFramesParams;
    const sized = { at: "0", item: "g", kind: "graphic", code: "TEMPLATE_UNCHECKED", details: { reason: "sizeUnchecked", side: 1024, fingerprint: "fp1", retryable: true } };
    const skipped = [sized, { at: "1", item: "c", kind: "clip", code: "ORIGINALS_MISSING", details: { reason: "missing" } }];
    const frames = [{ key: keys[0], at: "0" }, { key: keys[1], at: "1" }];
    const ctx = { job: { id: "j1", params }, result: { frames, skipped }, extra: undefined, rerun: false, items: new Map() } as never;
    await Effect.runPromise(kind.onSucceeded!(ctx) as Effect.Effect<unknown, FinError>);
    expect(events).toEqual([
      `commit ${keys[0]}`,
      `commit ${keys[1]}`,
      `settle ${keys[0]} ${JSON.stringify({ waits: [{ fingerprint: "fp1", side: 1024 }], skipped: [sized] })}`,
      `settle ${keys[1]} null`,
    ]);
  });

  test("a marked frame is served, its skip reported, until its check is decided; then drawn again once (#238 review F5)", async () => {
    let pass: TemplateChecked = { fingerprint: "fp1", blake3: "b".repeat(64) };
    const retry = makePreviewRetry(realpathSync(mkdtempSync(join(tmpdir(), "fin-preview-retry-"))), { passing: async () => pass, refused: async () => false });
    const f = fakes({ retry });
    const first = await run(f.ask());
    expect(first.frames.map((x) => x.cached)).toEqual([false, false]);
    const key = first.frames[0]!.key;
    const skip = { at: "0", code: "TEMPLATE_UNCHECKED", details: { reason: "sizeUnchecked", side: 1024, fingerprint: "fp1", retryable: true } };
    await retry.settle(key, { waits: [{ fingerprint: "fp1", side: 1024 }], skipped: [skip] });
    // The check is not decided: served as it is, the skip reported again, nothing drawn.
    const waiting = await run(f.ask());
    expect(waiting.frames.map((x) => x.cached)).toEqual([true, true]);
    expect(waiting.skipped).toEqual([skip]);
    expect(f.jobs()).toBe(1);
    // Decided: removed and drawn again, once; the mark is cleared with the entry.
    pass = { ...pass, side: 2048 };
    const second = await run(f.ask());
    expect(second.frames.map((x) => x.cached)).toEqual([false, true]);
    expect(f.submitted[1]?.keys).toEqual([key]);
    const third = await run(f.ask());
    expect(third.frames.map((x) => x.cached)).toEqual([true, true]);
    expect(third.skipped ?? []).toEqual([]);
    expect(f.jobs()).toBe(2);
  });

  test("a mark is cleared only with its entry removed: absent or held keeps it (#238 review F3)", async () => {
    const passing = async () => ({ fingerprint: "fp1", blake3: "b".repeat(64) });
    const retry = makePreviewRetry(realpathSync(mkdtempSync(join(tmpdir(), "fin-preview-retry-"))), { passing, refused: async () => false });
    const mark = { waits: [{ fingerprint: "fp1" }], skipped: ["s"] };
    const k = "c".repeat(64);
    await retry.settle(k, mark);
    const discard = (r: "removed" | "absent" | "held") => ({ discard: async () => r });
    expect(await retry.redraw(discard("held"), k)).toEqual({ redraw: false, skipped: ["s"] });
    // Not committed yet (or evicted): drawn, and the mark stays for that draw to settle.
    expect(await retry.redraw(discard("absent"), k)).toEqual({ redraw: true });
    expect(await retry.redraw(discard("removed"), k)).toEqual({ redraw: true });
    expect(await retry.redraw(discard("removed"), k)).toEqual({ redraw: false });
    // A draw without the skip clears a mark; one with it marks again.
    await retry.settle(k, mark);
    await retry.settle(k, undefined);
    expect(await retry.redraw(discard("removed"), k)).toEqual({ redraw: false });
  });

  test("a base wait a kept refusal decides: drawn again once, then final, never marked again (#238 re-check N2)", async () => {
    let refused = false;
    const retry = makePreviewRetry(realpathSync(mkdtempSync(join(tmpdir(), "fin-preview-retry-"))), { passing: async () => undefined, refused: async () => refused });
    const mark = { waits: [{ fingerprint: "fp1" }], skipped: ["noVerdict"] };
    const k = "d".repeat(64);
    const removed = { discard: async () => "removed" as const };
    await retry.settle(k, mark);
    expect(await retry.redraw(removed, k)).toEqual({ redraw: false, skipped: ["noVerdict"] });
    // The base check refused the bytes and the refusal is kept: decided, drawn again once.
    refused = true;
    expect(await retry.redraw(removed, k)).toEqual({ redraw: true });
    // That draw skips the template `noVerdict` again (the worker lists passes only): not marked.
    await retry.settle(k, mark);
    expect(await retry.redraw(removed, k)).toEqual({ redraw: false });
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
  // lavapipe on Linux; a Mac or Windows host draws on its own adapter (`FIN_REQUIRE_GPU=1` there
  // has no software one to find).
  if (process.platform === "linux") process.env.FIN_GPU ??= "software";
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
  const projects: Pick<ProjectRegistryShape, "prepareMediaJob" | "dirOf" | "onBranch" | "rootsOf"> = {
    onBranch: <A>(projectId: string, branch: string, f: (e: Engine, b: string, roots: string) => Promise<string>) =>
      projectId !== pid ? unknown() : Effect.tryPromise({ try: async () => JSON.parse(await f(p.engine, branch, JSON.stringify(p.roots))) as A, catch: toFinError }),
    prepareMediaJob: (projectId, branch, timeline, at, inputDir, fontCache, paramsJson) =>
      projectId !== pid
        ? unknown()
        : Effect.tryPromise({ try: async () => JSON.parse(await p.engine.prepareMediaJob(branch, timeline, [...at], inputDir, { fontCache: fontCache ?? null, ...(paramsJson === undefined ? {} : { paramsJson }) })), catch: toFinError }),
    dirOf: (projectId) => (projectId === pid ? p.dir : undefined),
    rootsOf: (projectId) => (projectId === pid ? p.roots : undefined),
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
    snapshot: (_: string, b: string) => Effect.tryPromise({ try: async () => JSON.parse(await p.engine.snapshot(b)) as { rev: number; project: unknown; generation: { incarnation: string; n: number } }, catch: toFinError }),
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

const tx = (txId: string, baseRev: number, ops: unknown[]) => JSON.stringify({ txId, author: "test", branch: "main", baseRev, schemaVersion: SCHEMA_VERSION, ops });

describe("the job and the cache", () => {
  test("preview_frames_cached_by_plan_hash", async () => {
    const s = await setup();
    const first = answerOf(await s.ask());
    if (first === undefined) return;
    expect(s.submits()).toBe(1);
    expect(first.frames.map((f) => f.cached)).toEqual([false, false]);
    for (const f of first.frames) {
      // Each frame the job drew carries its cost.
      expect(f.bytes, f.at).toBeGreaterThan(0);
      expect(f.renderMicros, f.at).toBeGreaterThan(0);
      // `lookProject`'s timeline is a new project's: portrait 1080 × 1920, fitted to 360 × 640.
      expect(f).toMatchObject({ width: 360, height: 640 });
      expect(f.file).toBe(`${f.at.replace("/", "_")}${f.at.includes("/") ? "" : "_1"}-360x640-${f.plan.slice(0, 8)}.webp`);
      const meta = await s.cache.lookup(f.key);
      expect(meta).toMatchObject({ recipe: "preview", recipeVersion: 1, fingerprint: f.plan, files: [{ name: f.file }] });
    }
    // A commit that changes no plan at these times (an asset nothing uses): a new rev, the same
    // plans, so the same entries, answered from the cache without a job.
    await s.p.engine.commit(tx("t2", 1, [{ op: "asset.add", id: "$a9", location: projectLocation("media/other.mp4"), duration: "1", video: { width: 160, height: 90, rate: "30" }, fingerprint: fakeFp2("a9") }]));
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

// Analysis frame feeds of project assets (6B-2 plan Task 16, Decisions 14, 15 and 17; sub-project 6
// spec §3.3, §7.2 `frames`): the `media.frames` RPC.
// - **Refusals first** (#254): the request's own fields (`sample`, `maxSide`, `format`, `range`),
//   of a bad shape or out of range, are `INVALID_REQUEST {field}` (`mediaFramesCheck`: the field's
//   path in the request, a fix) before the snapshot, the original or the GPU is looked at.
// - **The original only** (OD5, Decision 15): the asset's file (from the branch's snapshot) is
//   probed for its codec, display size, frame count and duration; an offline original is
//   `ORIGINALS_MISSING {asset}` (its path kept out of the error), and no proxy is ever read.
// - **The GPU identity** (Decision 14): the capability report's `gpu` as `mediaFeedGpu` makes it
//   (`FeedGpu`: an adapter without driver strings named by its backend, name and OS build). No
//   GPU is `GPU_UNAVAILABLE {reason: noAdapter}`; an answer without `driverId` (from before it was
//   recorded) is re-probed first (`reprobe`), and still none is `GPU_UNAVAILABLE {reason:
//   driverUnknown}`. The probe's answer stands in for the cached one while the cache names the
//   same GPU (#254: the shared cache never replaces a final answer, so it is kept here); a failed
//   or provisional probe is not kept, and one owner's concurrent requests share one probe. The
//   key is `mediaFramesPlan`'s (fin-media's `plan_frames`): it carries the identity and the
//   decoder class the report names first for the codec, so another GPU or driver is another
//   entry.
// - **A cache hit** answers at once (`serve` records that the entry serves the project and pins it
//   while the project is open), with the entry's `feed.json` as its `FramesResult`; otherwise a job
//   is submitted (dedupe: the key) at `normal` priority and, unless `wait: false`, waited for.
// - **`adapterChanged`** (Decision 17): a worker whose GPU is not the keyed one fails the job
//   `GPU_UNAVAILABLE {reason: adapterChanged, actual}`; the request is planned again once with
//   `actual` (a cache hit for that identity answers at once); a second mismatch fails the request.
//   The service remembers `actual` (design 2026-11-20): per report identity, learned from any of its
//   jobs that ends so (`jobEnded`, from the wiring's `onDone`, whoever waited for it) under the
//   report identity it was keyed for (the latest end wins); a request keys with it under that report.
import { isBusy, ORIGINAL_FS } from "./original-fs.ts";
import type { FinError, JobOwner, JobView } from "@finisher/contracts";
import type { FeedGpu, FramesParams, FramesPlan, FramesRange, FramesResult, FramesSample, GpuAdapter, MediaInfo, VideoCodec } from "@finisher/core-types";
import { type MediaCache, mediaFeedGpu, mediaFramesCheck, mediaFramesPlan } from "@finisher/fin-node";
import { mediaProbeWorker, workerBackedProbe } from "./probe-worker.ts";
import { Effect, Exit } from "effect";
import { attempt, finError, finErrorRaw } from "../errors.ts";
import type { JobEngine } from "../jobs/api.ts";
import { MEDIA_CAPABILITIES } from "../jobs/kinds/media.capabilities.ts";
import { MEDIA_FRAMES } from "../jobs/kinds/media.frames.ts";
import { decodersOf } from "../jobs/kinds/media.proxy.ts";
import type { ProjectRegistryShape } from "../projects.ts";
import { provisional } from "./caps.ts";
import { checkFeedEntry } from "./frames-entry.ts";
import { PROXY_WAIT_MS, scrubPath } from "./proxy.ts";
import { assetFile } from "./roots.ts";
import { hostOf, sourceTables } from "./table-memory.ts";

export interface FramesRequest {
  readonly projectId: string;
  readonly asset: string;
  readonly branch?: string | undefined;
  readonly sample: FramesSample;
  readonly maxSide?: number | undefined;
  readonly format?: "rgb8" | "gray8" | undefined;
  readonly range?: FramesRange | undefined;
  /** Default true: wait up to `PROXY_WAIT_MS` for the job. */
  readonly wait?: boolean | undefined;
}

/** What `media.frames` answers: `ready` with the feed (`cached`: it was before this call), or `making` with its job. */
export interface FramesAnswer {
  readonly key: string;
  readonly state: "ready" | "making";
  readonly cached?: boolean;
  readonly job?: string;
  readonly result?: FramesResult;
}

export interface FramesServiceDeps {
  readonly registry: Pick<ProjectRegistryShape, "ensure" | "snapshot" | "resolveBranch" | "dirOf" | "rootsOf">;
  readonly engine: Pick<JobEngine, "submit" | "wait" | "get">;
  /** The cached `media.capabilities` answer (`media/caps.ts`). */
  readonly capabilities: (owner: JobOwner) => Effect.Effect<unknown, FinError>;
  /** A fresh capability answer, asked when the cached one has no driver identity. */
  readonly reprobe: (owner: JobOwner) => Effect.Effect<unknown, FinError>;
  readonly cache: () => MediaCache | undefined;
  /** The file's probe (`Probe` JSON) for `projectId`: by default fin-node's in-process probe, a file over its sample limit probed by a `media.probe` job (`media/probe-worker.ts`, MEDIAIO-2 part 2). */
  readonly probe?: (path: string, projectId?: string) => Promise<string>;
}

export interface FramesService {
  readonly request: (owner: JobOwner, req: FramesRequest) => Effect.Effect<FramesAnswer, FinError>;
  /** A `media.frames` job ended (the engine's `onDone`): an `adapterChanged` teaches the worker's GPU. */
  readonly jobEnded: (job: JobView) => void;
}

const MAKING = new Set(["queued", "running", "paused"]);

interface AssetJson {
  readonly kind?: string;
  readonly location?: unknown;
  readonly fingerprint?: string;
  readonly video?: unknown;
}

function errorOf(job: JobView): FinError {
  const e = job.error;
  return e === undefined || e === null ? finError("JOB_FAILED", `the frame feed job ended ${job.state}`, { job: job.id, state: job.state }) : finErrorRaw(e.code, e.message, e.details, e.fix);
}

/** The worker's own GPU identity a failed job names (`adapterChanged`), else `undefined`; one
 * that is not a whole `FeedGpu` is not an identity to key with (nor to retry with). */
export function adapterChangedOf(e: FinError): FeedGpu | undefined {
  if (e.code !== "GPU_UNAVAILABLE") return undefined;
  const d = e.details as { reason?: unknown; actual?: unknown } | undefined;
  if (d?.reason !== "adapterChanged" || !isFeedGpu(d.actual)) return undefined;
  // Its six fields only: the planner refuses a field it does not know.
  const { backend, name, vendor, device, software, driverId } = d.actual;
  return { backend, name, vendor, device, software, driverId };
}

const isU32 = (v: unknown): boolean => Number.isInteger(v) && (v as number) >= 0 && (v as number) <= 0xffff_ffff;

/** UTF-8 bytes within `min..=max` (the native planner measures `str::len`). */
const bytesIn = (v: unknown, min: number, max: number): boolean => typeof v === "string" && Buffer.byteLength(v, "utf8") >= min && Buffer.byteLength(v, "utf8") <= max;

/** A whole `FeedGpu`, as the native planner accepts one (`vendor` and `device` are `u32`, the
 * backend 1-32 bytes, the name at most 256, `fin-media` `jobs/frames.rs`). */
function isFeedGpu(g: unknown): g is FeedGpu {
  const o = g as Record<string, unknown> | null;
  return (
    typeof o === "object" && o !== null && bytesIn(o.backend, 1, 32) && bytesIn(o.name, 0, 256) && isU32(o.vendor) && isU32(o.device) &&
    typeof o.software === "boolean" && typeof o.driverId === "string" && /^[0-9a-f]{16}$/.test(o.driverId)
  );
}

/** A report identity's key among the learned ones. */
const gpuKey = (g: FeedGpu): string => JSON.stringify([g.backend, g.name, g.vendor, g.device, g.software, g.driverId]);
/** Report identities a run remembers a worker identity for (they change on a driver update). */
const LEARNED_MAX = 8;

const gpuOf = (report: unknown): GpuAdapter | undefined => {
  const g = typeof report === "object" && report !== null ? (report as { gpu?: unknown }).gpu : undefined;
  return typeof g === "object" && g !== null ? (g as GpuAdapter) : undefined;
};

/**
 * A fresh capability answer, by a `media.capabilities` job of its own (the wiring's `reprobe`):
 * the job's own error when it fails (with `details.job`), `JOB_FAILED {job, state}` when it ends
 * otherwise, `WAIT_TIMEOUT {job}` past `timeoutMs`; never `driverUnknown`, which is the answer's.
 */
export function capabilityReprobe(engine: Pick<JobEngine, "submit" | "wait">, timeoutMs = 120_000): (owner: JobOwner) => Effect.Effect<unknown, FinError> {
  return (owner) =>
    Effect.gen(function* () {
      const job = yield* engine.submit(owner, { kind: MEDIA_CAPABILITIES, params: {} });
      const [done] = yield* engine.wait([job.id], { timeoutMs }).pipe(
        Effect.mapError((e) => (e.code === "WAIT_TIMEOUT" ? finError(e.code, "the GPU re-probe is still running", { ...(e.details as object), job: job.id }, "ask again shortly") : e)),
      );
      const view = done as JobView | undefined;
      if (view?.state === "succeeded") return view.result;
      const e = view?.error;
      if (e != null) return yield* Effect.fail(finErrorRaw(e.code, e.message, { ...(e.details as object), job: job.id }, e.fix));
      return yield* Effect.fail(finError("JOB_FAILED", `the GPU re-probe ended ${view?.state ?? "unseen"}`, { job: job.id, state: view?.state ?? null }));
    });
}

export function makeFramesService(deps: FramesServiceDeps): FramesService {
  const probe = deps.probe ?? workerBackedProbe(mediaProbeWorker({ engine: () => deps.engine }));
  /** The worker's own GPU identity under each report identity (Decision 17): the latest job end
   * that named it wins, and a report's entry is never touched by a job keyed under another. */
  const learned = new Map<string, FeedGpu>();
  /** Each unended job this service submitted: the report identity it was keyed under. */
  const pending = new Map<string, FeedGpu>();
  /** A job's end, learned once whichever path sees it first (the waiter or the engine's `onDone`). */
  const ended = (id: string, e: FinError | undefined): void => {
    const report = pending.get(id);
    if (report === undefined) return;
    pending.delete(id);
    const actual = e === undefined ? undefined : adapterChangedOf(e);
    if (actual === undefined) return;
    const k = gpuKey(report);
    learned.delete(k);
    learned.set(k, actual);
    if (learned.size > LEARNED_MAX) learned.delete(learned.keys().next().value!);
  };
  const jobEnded = (job: JobView): void => {
    if (job.kind !== MEDIA_FRAMES || MAKING.has(job.state)) return;
    ended(job.id, job.state === "failed" ? errorOf(job) : undefined);
  };

  /** The original's probe (`ASSET_NOT_FOUND`, `ASSET_TYPE_UNSUPPORTED`, `ORIGINALS_MISSING`). */
  const original = (projectId: string, asset: string, requested: string | undefined) =>
    Effect.gen(function* () {
      yield* deps.registry.ensure(projectId);
      const branch = yield* deps.registry.resolveBranch(projectId, requested ?? "main");
      const snap = yield* deps.registry.snapshot(projectId, branch);
      const assets = ((snap.project as { assets?: Record<string, AssetJson> } | null)?.assets ?? {}) as Record<string, AssetJson>;
      const a = Object.hasOwn(assets, asset) ? assets[asset] : undefined;
      if (a === undefined) return yield* Effect.fail(finError("ASSET_NOT_FOUND", `no asset ${asset} on ${branch}`, { asset, branch }, "use the id of an existing asset"));
      if (a.kind !== "media" || typeof a.fingerprint !== "string" || typeof a.video !== "object" || a.video === null) {
        return yield* Effect.fail(finError("ASSET_TYPE_UNSUPPORTED", `asset ${asset} is not a video asset`, { asset, kind: a.kind ?? null }, "ask for frame feeds of video assets"));
      }
      const path = yield* assetFile(deps.registry, projectId, asset, a);
      // Under the shared limiter (#218): a stalled volume answers `MEDIA_BUSY`, not missing.
      const present = yield* attempt(() => ORIGINAL_FS.stat(path).then((s) => s.isFile(), (e: unknown) => (isBusy(e) ? Promise.reject(e) : false))).pipe(
        Effect.mapError((e) => scrubPath(e, path, asset)),
      );
      if (!present) return yield* Effect.fail(finError("ORIGINALS_MISSING", `the original of asset ${asset} is offline`, { asset, reason: "missing" }, "reconnect the drive that holds it, or relink the asset"));
      const json = yield* attempt(() => probe(path, projectId)).pipe(Effect.mapError((e) => scrubPath(e, path, asset)));
      const probed = JSON.parse(json) as { media?: MediaInfo };
      const media = probed.media;
      const video = media?.video;
      if (media === undefined || video == null) return yield* Effect.fail(finError("ASSET_TYPE_UNSUPPORTED", "the asset's file has no video track", { asset, reason: "noVideo" }, "ask for frame feeds of video assets"));
      return { branch, fingerprint: a.fingerprint, media, video, tables: sourceTables(probed, asset) };
    });

  /** A re-probe's answer, standing in for the cached answer whose GPU (by content: the cache
   * serves a new object each ask) named no driver, until the cache names another GPU (#254). */
  let reprobed: { readonly stale: string; readonly report: unknown } | undefined;
  /** The re-probes in flight, by owner and cached GPU: shared by one owner's requests that ask
   * meanwhile (one `media.capabilities` job), as the engine dedupes only within an owner, so
   * another owner's refusal (a plan-mode session's `MODE_FORBIDS`) or job never reaches them;
   * each dropped once it ends. */
  const probing = new Map<string, Promise<Exit.Exit<unknown, FinError>>>();
  const reprobe = (owner: JobOwner, stale: string): Effect.Effect<unknown, FinError> =>
    Effect.gen(function* () {
      const key = JSON.stringify([owner.kind, owner.id, stale]);
      let shared = probing.get(key);
      if (shared === undefined) {
        // Run detached, as the requests share it: neither a requester's interrupt nor the
        // server's shutdown interrupts it, and it ends with its job (`media.capabilities`, bounded
        // by its wait). Harmless while `deps.reprobe` needs no services of the caller's scope;
        // one that does must be run in the service's own scope instead (#596).
        const mine = Effect.runPromiseExit(deps.reprobe(owner));
        probing.set(key, mine);
        void mine.then(() => {
          if (probing.get(key) === mine) probing.delete(key);
        });
        shared = mine;
      }
      const pending = shared;
      const exit = yield* Effect.promise(() => pending);
      if (Exit.isFailure(exit)) return yield* Effect.failCause(exit.cause);
      // A failed or provisional probe is not kept: the next request asks again.
      if (!provisional(exit.value)) reprobed = { stale, report: exit.value };
      return exit.value;
    });

  /** The report's GPU as a feed identity, re-probed once when it has no driver identity. */
  const identity = (owner: JobOwner) =>
    Effect.gen(function* () {
      let report = yield* deps.capabilities(owner);
      let g = gpuOf(report);
      if (g === undefined) return yield* Effect.fail(finError("GPU_UNAVAILABLE", "this machine's media worker has no GPU adapter: frame feeds are computed on the GPU", { reason: "noAdapter" }, "check the GPU driver (fin doctor), then restart finisherd"));
      let feed = g.driverId == null ? null : yield* attempt(async () => mediaFeedGpu(g!));
      if (feed === null) {
        const stale = JSON.stringify(g);
        report = reprobed?.stale === stale ? reprobed.report : yield* reprobe(owner, stale);
        g = gpuOf(report);
        feed = g?.driverId == null ? null : yield* attempt(async () => mediaFeedGpu(g!));
      }
      if (feed === null) return yield* Effect.fail(finError("GPU_UNAVAILABLE", "the capability answer does not identify the GPU's driver", { reason: "driverUnknown" }, "restart finisherd so the GPU is probed again"));
      return { report, feed };
    });

  const request = (owner: JobOwner, req: FramesRequest): Effect.Effect<FramesAnswer, FinError> =>
    Effect.gen(function* () {
      yield* attempt(async () =>
        mediaFramesCheck({
          sample: req.sample,
          ...(req.maxSide === undefined ? {} : { maxSide: req.maxSide }),
          ...(req.format === undefined ? {} : { format: req.format }),
          ...(req.range === undefined ? {} : { range: req.range }),
        }),
      );
      const src = yield* original(req.projectId, req.asset, req.branch);
      const { report, feed } = yield* identity(owner);
      const cache = deps.cache();
      const planFor = (gpu: FeedGpu): Effect.Effect<FramesPlan, FinError> =>
        attempt(async () =>
          mediaFramesPlan({
            fingerprint: src.fingerprint,
            sample: req.sample,
            ...(req.maxSide === undefined ? {} : { maxSide: req.maxSide }),
            ...(req.format === undefined ? {} : { format: req.format }),
            ...(req.range === undefined ? {} : { range: req.range }),
            gpu,
            sourceCodec: src.video.codec as VideoCodec,
            decoders: decodersOf(report, src.video.codec),
            display: src.video.display,
            sourceFrames: src.video.frames,
            duration: src.media.duration,
          }),
        );
      const paramsOf = (plan: FramesPlan, gpu: FeedGpu): FramesParams => ({
        source: { fingerprint: src.fingerprint, asset: req.asset },
        sample: req.sample,
        maxSide: plan.maxSide,
        format: plan.format,
        ...(req.range === undefined ? {} : { range: req.range }),
        gpu,
        decoderClass: plan.decoderClass,
        display: src.video.display,
        frames: plan.frames,
        chunks: plan.chunks,
        key: plan.key,
        projectId: req.projectId,
        branch: src.branch,
      });
      // The worker's identity while the report names the GPU it was learned under; a learned one
      // is forgotten only when the plan refuses it and takes the report's (a request the plan
      // refuses whatever the GPU keeps it).
      const slot = learned.get(gpuKey(feed));
      let feedOf = slot ?? feed;
      let planned: FramesPlan;
      const first = yield* Effect.result(planFor(feedOf));
      if (first._tag === "Success") planned = first.success;
      else if (feedOf === feed) return yield* Effect.fail(first.failure);
      else {
        feedOf = feed;
        planned = yield* planFor(feedOf);
        if (learned.get(gpuKey(feed)) === slot) learned.delete(gpuKey(feed));
      }
      const hit = (key: string): Effect.Effect<FramesAnswer | undefined, FinError> =>
        Effect.gen(function* () {
          if (cache === undefined) return undefined;
          const meta = yield* attempt(() => cache.lookup(key));
          const dir = cache.entryDir(key);
          if (meta === null || dir === null) return undefined;
          yield* attempt(() => cache.serve(key, [req.projectId]));
          const result = yield* attempt(() => checkFeedEntry(dir, paramsOf(planned, feedOf)));
          return { key, state: "ready", cached: true, result };
        });
      // Once, then once more with the worker's own identity when it differed (Decision 17).
      for (let attemptNo = 0; ; attemptNo++) {
        const cached = yield* hit(planned.key);
        if (cached !== undefined) return cached;
        const job = yield* deps.engine.submit(owner, { kind: MEDIA_FRAMES, params: paramsOf(planned, feedOf), project: req.projectId, priority: "normal", ...hostOf(src.tables) });
        if (job.state !== "succeeded" && !pending.has(job.id)) pending.set(job.id, feed);
        const failed = (view: JobView): Effect.Effect<FeedGpu, FinError> => {
          const e = errorOf(view);
          ended(view.id, e);
          const actual = adapterChangedOf(e);
          return actual !== undefined && attemptNo === 0 ? Effect.succeed(actual) : Effect.fail(e);
        };
        let actual: FeedGpu;
        if (!MAKING.has(job.state) && job.state !== "succeeded") {
          actual = yield* failed(job);
        } else if (req.wait === false && job.state !== "succeeded") {
          return { key: planned.key, state: "making", job: job.id };
        } else {
          const [done] = yield* deps.engine.wait([job.id], { timeoutMs: PROXY_WAIT_MS }).pipe(
            Effect.mapError((e) => (e.code === "WAIT_TIMEOUT" ? finError(e.code, e.message, { ...(e.details as object), job: job.id }, "the frame feed is still being made: fin wait <job>") : e)),
          );
          const view = done as JobView;
          if (view.state === "succeeded") {
            ended(job.id, undefined);
            const result = (view.result as { result?: FramesResult } | null | undefined)?.result;
            return { key: planned.key, state: "ready", job: job.id, ...(result === undefined ? {} : { result }) };
          }
          actual = yield* failed(view);
        }
        feedOf = actual;
        planned = yield* planFor(feedOf);
      }
    });

  return { request, jobEnded };
}

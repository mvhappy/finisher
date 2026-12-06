// `media.previewFrames` (6F plan Task 19, Decision 22; sub-project 6 spec §12): scrub frames
// rendered by the server for a preview client without WebGPU, and the Lottie rasters of a
// layer-only render while T2 is unmeasured. The RPC:
// - reads the branch head once (`rev`, the timeline, its extent: a time outside `[0, extent]` is
//   `INVALID_RANGE`, as `media.look`), and plans each frame from the plan `eval.frame` answers
//   (`mediaPreviewFramesPlan`: the `preview` cache key over the plan hash, the render selection,
//   the size and the plan's assets' fingerprints; the size; the file name, from host values only);
// - answers the frames the cache holds at once (`serve` records that they serve the project);
// - for the others, waits for the capability answer first (6D review S1, spec §5.2: the answer pins
//   the media GPU adapter, as for a look), submits one `media.previewFrames` job (dedupe: the
//   project and the keys) and waits for it, within one deadline (the look's budget);
// - answers every frame with its key and file, which `media.url {key, file}` turns into a URL.
// Deviation from §12's "WebP over the binary channel" (Owner question 6): no binary channel
// exists; the frames are cache entries fetched through capability URLs, as thumbnails are.
import type { FinError, JobOwner, JobView } from "@finisher/contracts";
import type { PreviewFramePlan, PreviewFramesParams } from "@finisher/core-types";
import type { Engine, MediaCache } from "@finisher/fin-node";
import { mediaPreviewFramesPlan } from "@finisher/fin-node";
import { Effect } from "effect";
import { attempt, finError, finErrorRaw } from "../errors.ts";
import type { JobEngine } from "../jobs/api.ts";
import { MEDIA_PREVIEW_FRAMES } from "../jobs/kinds/media.previewFrames.ts";
import type { ProjectRegistryShape } from "../projects.ts";
import { beforeGpuJob } from "./caps.ts";
import type { PreviewRetry } from "./preview-retry.ts";
import { type Deadline, deadlineIn, waitLeft, within } from "./deadline.ts";
import { extent, LOOK_WAIT_MS, le, rational, show, type TimelineJson } from "./look.ts";

/** At most this many times in one request (`PREVIEW_MAX_TIMES`). */
export const PREVIEW_MAX_TIMES = 8;
/** The longest side of a frame (`PREVIEW_MAX_SIDE`), and the default. */
export const PREVIEW_MAX_SIDE = 960;
export const PREVIEW_DEFAULT_SIDE = 640;
/** The most items one layer-only render selects (`PREVIEW_MAX_LAYERS`). */
export const PREVIEW_MAX_LAYERS = 64;
/** The longest item id a selection may name, in UTF-8 bytes (`ITEM_ID_MAX`). */
export const PREVIEW_ITEM_ID_MAX = 128;

export interface PreviewFramesRequest {
  readonly projectId: string;
  readonly timeline: string;
  readonly branch?: string | undefined;
  /** Timeline times (rational seconds), 1 to 8. */
  readonly at: ReadonlyArray<string>;
  /** 1 to 960; 640 when absent. */
  readonly maxSide?: number | undefined;
  /** Draw these items alone, on transparent black (straight alpha); every layer when absent. */
  readonly layers?: ReadonlyArray<string> | undefined;
}

/** One frame of the answer: `media.url {key, file}` fetches it. */
export interface PreviewFrameAnswer {
  readonly at: string;
  readonly key: string;
  readonly file: string;
  readonly width: number;
  readonly height: number;
  /** The plan's BLAKE3. */
  readonly plan: string;
  /** In the cache before this call. */
  readonly cached: boolean;
  /** A frame this call's job drew: its WebP's size and its render time (Owner question 6 (a)). */
  readonly bytes?: number;
  readonly renderMicros?: number;
}

export interface PreviewFramesAnswer {
  readonly timeline: string;
  readonly rev: number;
  /** In `at` order (a time asked twice is answered once). */
  readonly frames: ReadonlyArray<PreviewFrameAnswer>;
  /** The job that made the frames the cache did not hold. */
  readonly job?: string;
  /** What the job's frames left out (the generated `LookSkipped`s), when it ran. */
  readonly skipped?: ReadonlyArray<unknown>;
}

/** The plan JSON at `at`, exactly as `eval.frame` answers it (its BLAKE3 is the plan hash). */
export type EvalFrameJson = (projectId: string, branch: string, timeline: string, at: string, rev: number) => Effect.Effect<string, FinError>;

/** [`EvalFrameJson`] through the registry's `onBranch` (the engine's `evalFrame`, its JSON kept as text). */
export function evalFrameVia(onBranch: ProjectRegistryShape["onBranch"]): EvalFrameJson {
  return (projectId, branch, timeline, at, rev) =>
    Effect.map(
      onBranch<{ readonly plan: string }>(projectId, branch, async (engine: Engine, b) => JSON.stringify({ plan: await engine.evalFrame(b, timeline, at, rev) })),
      (r) => r.plan,
    );
}

export interface PreviewFramesDeps {
  readonly registry: Pick<ProjectRegistryShape, "ensure" | "snapshot" | "resolveBranch">;
  readonly evalFrame: EvalFrameJson;
  readonly engine: Pick<JobEngine, "submit" | "wait">;
  readonly capabilities?: (owner: JobOwner) => Effect.Effect<unknown, FinError>;
  readonly cache: () => MediaCache | undefined;
  /** Entries whose template waited for a check, drawn again once it is decided (#238 review B1, F5). */
  readonly retry?: Pick<PreviewRetry, "redraw">;
  /** The submitter's state of each job (`SubmitSpec.host`): `WHILE_OPEN` for a registry that opens no project (#1148). */
  readonly host?: unknown;
  /** The deadline's length (tests); default the look's budget. */
  readonly waitMs?: number;
}

export interface PreviewFramesService {
  readonly request: (owner: JobOwner, req: PreviewFramesRequest) => Effect.Effect<PreviewFramesAnswer, FinError>;
}

const MAKING = new Set(["queued", "running", "paused"]);

const range = (field: string, message: string, details: Record<string, unknown>, fix: string): FinError => finError("INVALID_RANGE", message, { field, ...details }, fix);

/** The checks that need no project. */
function checkRequest(r: PreviewFramesRequest): FinError | undefined {
  if (r.at.length < 1 || r.at.length > PREVIEW_MAX_TIMES) {
    return range("at", `media.previewFrames takes 1 to ${PREVIEW_MAX_TIMES} times, not ${r.at.length}`, { count: r.at.length, min: 1, max: PREVIEW_MAX_TIMES }, "ask for fewer times, or in several calls");
  }
  const side = r.maxSide ?? PREVIEW_DEFAULT_SIDE;
  if (!Number.isInteger(side) || side < 1 || side > PREVIEW_MAX_SIDE) {
    return range("maxSide", `maxSide ${side} is outside 1 to ${PREVIEW_MAX_SIDE}`, { maxSide: side, min: 1, max: PREVIEW_MAX_SIDE }, `a preview frame's longest side is 1 to ${PREVIEW_MAX_SIDE} pixels`);
  }
  if (r.layers !== undefined && (r.layers.length < 1 || r.layers.length > PREVIEW_MAX_LAYERS)) {
    return range("layers", `layers names 1 to ${PREVIEW_MAX_LAYERS} item ids`, { count: r.layers.length, min: 1, max: PREVIEW_MAX_LAYERS }, "leave layers out for the whole frame");
  }
  const long = r.layers?.find((l) => l.length === 0 || Buffer.byteLength(l, "utf8") > PREVIEW_ITEM_ID_MAX);
  if (long !== undefined) {
    return range("layers", `an item id in layers is 1 to ${PREVIEW_ITEM_ID_MAX} bytes`, { bytes: Buffer.byteLength(long, "utf8"), min: 1, max: PREVIEW_ITEM_ID_MAX }, "name the items by their ids");
  }
  return undefined;
}

function errorOf(job: JobView): FinError {
  const e = job.error;
  return e === undefined || e === null ? finError("JOB_FAILED", `the preview frames job ended ${job.state}`, { job: job.id, state: job.state }) : finErrorRaw(e.code, e.message, e.details, e.fix);
}

/** Whether the entry `key` holds `file` (it is served for `projects` when it does). */
async function held(cache: MediaCache, key: string, file: string, projects: ReadonlyArray<string>): Promise<boolean> {
  const meta = await cache.lookup(key);
  if (meta === null || !meta.files.some((f) => f.name === file)) return false;
  await cache.serve(key, projects);
  return true;
}

/**
 * A job's `PLAN_MISMATCH` because the branch moved between the RPC's snapshot and the job's
 * `prepare` (which snapshots the head it finds): the plan or a key the RPC planned is not the
 * worker's. The RPC plans again from the new head, once.
 */
const moved = (e: FinError): boolean => e.code === "PLAN_MISMATCH" && ["hash", "cacheKey", "noSample"].includes(String((e.details as { reason?: unknown } | undefined)?.reason));

export function makePreviewFramesService(deps: PreviewFramesDeps): PreviewFramesService {
  const request = (owner: JobOwner, req: PreviewFramesRequest): Effect.Effect<PreviewFramesAnswer, FinError> =>
    Effect.gen(function* () {
      const bad = checkRequest(req);
      if (bad !== undefined) return yield* Effect.fail(bad);
      // The branch may move while a job is prepared (an edit during a scrub): planned again from
      // the new head once, within the first attempt's deadline (started when it first waits); a
      // second move is the caller's to retry (`retryable`).
      let started: Deadline | undefined;
      const deadline = () => (started ??= deadlineIn(deps.waitMs ?? LOOK_WAIT_MS));
      return yield* once(owner, req, deadline).pipe(
        Effect.catchIf(moved, () => once(owner, req, deadline)),
        Effect.mapError((e) => (moved(e) ? finErrorRaw(e.code, "the branch moved while the preview frames were drawn", { ...(e.details as object), retryable: true }, "ask for the frames again") : e)),
      );
    });
  const once = (owner: JobOwner, req: PreviewFramesRequest, shared: () => Deadline): Effect.Effect<PreviewFramesAnswer, FinError> =>
    Effect.gen(function* () {
      const maxSide = req.maxSide ?? PREVIEW_DEFAULT_SIDE;
      yield* deps.registry.ensure(req.projectId);
      const branch = yield* deps.registry.resolveBranch(req.projectId, req.branch ?? "main");
      const snap = yield* deps.registry.snapshot(req.projectId, branch);
      const project = snap.project as { timelines?: ReadonlyArray<TimelineJson>; assets?: Readonly<Record<string, { readonly fingerprint?: string }>> } | null;
      const timelines = project?.timelines ?? [];
      const tl = timelines.find((t) => t.id === req.timeline);
      if (tl === undefined) {
        return yield* Effect.fail(finError("NOT_FOUND", `timeline ${req.timeline} does not exist`, { id: req.timeline, kind: "timeline", known: timelines.map((t) => t.id) }, "use the id of an existing timeline"));
      }
      const end = extent(tl);
      const times: string[] = [];
      for (const at of req.at) {
        const t = rational(at);
        if (t === undefined) return yield* Effect.fail(finError("INVALID_TIME", `at ${JSON.stringify(at)} is not a rational number of seconds`, { field: "at", value: at }, 'send seconds as "12" or "1001/30000"'));
        if (t.n < 0n || !le(t, end)) {
          return yield* Effect.fail(range("at", `time ${show(t)} is outside timeline ${tl.id} (0 to ${show(end)} seconds)`, { at: show(t), timeline: tl.id, duration: show(end) }, `ask for a time from 0 to ${show(end)}`));
        }
        if (!times.includes(show(t))) times.push(show(t));
      }
      const assets: Record<string, string> = {};
      for (const [id, a] of Object.entries(project?.assets ?? {})) if (typeof a?.fingerprint === "string") assets[id] = a.fingerprint;
      const layers = req.layers === undefined ? undefined : [...req.layers];
      const planned: PreviewFramePlan[] = [];
      for (const at of times) {
        const planJson = yield* deps.evalFrame(req.projectId, branch, tl.id, at, snap.rev);
        planned.push(yield* attempt(async () => mediaPreviewFramesPlan({ at, planJson, assets, maxSide, ...(layers === undefined ? {} : { layers }) })));
      }
      const cache = deps.cache();
      if (cache === undefined) return yield* Effect.fail(finError("CACHE_IO", "the media cache is not open: preview frames are kept there", { reason: "io" }, "check the volume that holds the server data, then restart finisherd"));
      const projects = [req.projectId];
      const cached: boolean[] = [];
      // A marked entry is drawn again once its checks are decided; until then it is served with its
      // skips reported again (`preview-retry.ts`).
      const stale: unknown[] = [];
      const { retry } = deps;
      for (const p of planned) {
        const r = retry === undefined ? { redraw: false as const } : yield* attempt(() => retry.redraw(cache, p.key));
        const hit = !r.redraw && (yield* attempt(() => held(cache, p.key, p.file, projects)));
        if (hit && !r.redraw && r.skipped !== undefined) stale.push(...r.skipped);
        cached.push(hit);
      }
      const answer = (made: { job?: string; skipped?: ReadonlyArray<unknown> } = {}, drawn: ReadonlyArray<{ key?: unknown; bytes?: unknown; renderMicros?: unknown }> = []): PreviewFramesAnswer => ({
        timeline: tl.id,
        rev: snap.rev,
        frames: planned.map((p, i) => {
          const d = drawn.find((f) => f.key === p.key);
          const cost = typeof d?.bytes === "number" && typeof d.renderMicros === "number" ? { bytes: d.bytes, renderMicros: d.renderMicros } : {};
          return { at: String(p.at), key: p.key, file: p.file, width: p.width, height: p.height, plan: p.plan, cached: cached[i] === true, ...cost };
        }),
        ...made,
      });
      const todo = planned.filter((_, i) => cached[i] !== true);
      if (todo.length === 0) return answer(stale.length === 0 ? {} : { skipped: stale });
      // One deadline for the capability answer and the job (as a look's), and for a re-plan's.
      const deadline = shared();
      yield* within(beforeGpuJob(deps.capabilities, owner), deadline, () => Effect.void);
      const params: PreviewFramesParams = {
        projectId: req.projectId,
        branch,
        rev: snap.rev,
        timeline: tl.id,
        at: todo.map((p) => p.at),
        maxSide,
        keys: todo.map((p) => p.key),
        planSamples: [],
        ...(todo[0]?.layers == null ? {} : { layers: [...todo[0].layers] }),
      };
      const host = deps.host === undefined ? {} : { host: deps.host };
      const job = yield* deps.engine.submit(owner, { kind: MEDIA_PREVIEW_FRAMES, params, project: req.projectId, ...host });
      if (!MAKING.has(job.state) && job.state !== "succeeded") return yield* Effect.fail(errorOf(job));
      const [done] = yield* deps.engine.wait([job.id], { timeoutMs: waitLeft(deadline) }).pipe(
        Effect.mapError((e) => (e.code === "WAIT_TIMEOUT" ? finError(e.code, e.message, { ...(e.details as object), job: job.id }, "the frames are still being drawn: ask again") : e)),
      );
      const view = done as JobView;
      if (view.state !== "succeeded") return yield* Effect.fail(errorOf(view));
      for (const p of todo) {
        if (!(yield* attempt(() => held(cache, p.key, p.file, projects)))) {
          return yield* Effect.fail(finError("JOB_FAILED", "the preview frames job did not leave the entry it was asked for", { job: job.id, key: p.key }));
        }
      }
      const result = view.result as { skipped?: ReadonlyArray<unknown>; frames?: ReadonlyArray<{ key?: unknown }> } | null | undefined;
      return answer({ job: job.id, skipped: [...stale, ...(result?.skipped ?? [])] }, result?.frames ?? []);
    });
  return { request };
}

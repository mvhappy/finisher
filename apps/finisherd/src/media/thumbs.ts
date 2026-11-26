// Thumbnails and filmstrips of project assets (6B-1 plan Task 15, Decision 17; sub-project 6 spec
// §3.2 item 6): the `media.thumbs` RPC.
// - **Refusals first:** a request field of a bad shape or out of range (`ThumbsParams::check`'s
//   bounds; `at`'s times canonical rationals, `mediaThumbsCheck`) is `INVALID_REQUEST {field}`
//   before anything is read (cp §4.3; #254), never the submit's `JOB_PARAMS_INVALID`.
// - **The cache first** (spec §7.2: a cached answer needs no original). The asset's content comes
//   from the branch's snapshot (nothing read), then its current `1080` proxy entry (`currentProxy`,
//   the one the job's manifest will list). With one, the key (Decision 11) is planned from what the
//   entry's `meta.json` records of the original (its decoder class and duration): the key the worker
//   computes from the same entry. Without one, the original is probed (the proxy service's
//   `source`, its path kept out of any error) and the key planned with the capability report's
//   decoders for its codec. Either way `mediaThumbsPlan` (fin-media's `plan_thumbs`).
// - **A cache hit** answers at once (`serve` records that the entry serves the project and pins it
//   while the project is open); otherwise a job is submitted (dedupe: the key) at `normal` priority
//   and, unless `wait: false`, waited for. A job that already ended (the poisoned job dedupe
//   answers) is answered with its error. The job's `prepare` lists the proxy in its manifest and
//   pins it for the job's life (`attachProxies`, Decision 12).
import type { FinError, JobOwner, JobView } from "@finisher/contracts";
import type { EntryMeta, ThumbsParams, ThumbsPlan, VideoCodec } from "@finisher/core-types";
import { type MediaCache, mediaThumbsCheck, mediaThumbsPlan } from "@finisher/fin-node";
import { Effect } from "effect";
import { attempt, finError, finErrorRaw } from "../errors.ts";
import type { JobEngine } from "../jobs/api.ts";
import { MEDIA_THUMBS } from "../jobs/kinds/media.thumbs.ts";
import { decodersOf } from "../jobs/kinds/media.proxy.ts";
import { beforeGpuJob, type CapabilitiesCache } from "./caps.ts";
import { PROXY_WAIT_MS, type ProxyService } from "./proxy.ts";
import { hostOf } from "./table-memory.ts";

/** The most thumbnails one request asks for (fin-media's `MAX_THUMBS`). */
export const MAX_THUMBS = 64;
/** The defaults: a thumbnail's longest side, a tile's height. */
export const DEFAULT_MAX_SIDE = 256;
export const DEFAULT_TILE_HEIGHT = 90;
/** A thumbnail's longest side and a tile's height, bounded as `ThumbsParams::check` bounds them
 * (fin-media's `MIN_THUMB_SIDE`…`MAX_THUMB_SIDE`, `MIN_TILE_HEIGHT`…`MAX_TILE_HEIGHT`; a test
 * holds them to the params' check). */
export const MIN_THUMB_SIDE = 2;
export const MAX_THUMB_SIDE = 512;
export const MIN_TILE_HEIGHT = 16;
export const MAX_TILE_HEIGHT = 360;

export interface ThumbsRequest {
  readonly projectId: string;
  readonly asset: string;
  readonly branch?: string | undefined;
  /** Source times (rational seconds): one thumbnail each. */
  readonly at?: ReadonlyArray<string> | undefined;
  /** The filmstrip. */
  readonly strip?: boolean | undefined;
  readonly maxSide?: number | undefined;
  readonly tileHeight?: number | undefined;
  /** Default true: wait up to `PROXY_WAIT_MS` for the job. */
  readonly wait?: boolean | undefined;
}

/** What `media.thumbs` answers. */
export interface ThumbsAnswer {
  readonly asset: string;
  readonly mode: "thumbs" | "strip";
  readonly key: string;
  /** `ready`: in the cache (`cached`: it was before this call); `making`: `job` makes it. */
  readonly state: "ready" | "making";
  /** Whether it was in the cache before this call (#571 item 19). */
  readonly cached: boolean;
  /** The job making it, `null` when none (a cache hit) or the server's own job does. */
  readonly job: string | null;
  /** The entry's files, when it is ready (`media.url` makes a URL of one): `result`, as proxy,
   * pcm and wave answer theirs (#571 item 20). */
  readonly result?: { readonly files: ReadonlyArray<{ readonly name: string; readonly bytes: number }> };
}

export interface ThumbsServiceDeps {
  readonly engine: Pick<JobEngine, "submit" | "wait" | "get">;
  readonly capabilities: (owner: JobOwner) => Effect.Effect<unknown, FinError>;
  readonly proxies: Pick<ProxyService, "source" | "asset">;
  readonly cache: () => MediaCache | undefined;
}

export interface ThumbsService {
  readonly request: (owner: JobOwner, req: ThumbsRequest) => Effect.Effect<ThumbsAnswer, FinError>;
}

const MAKING = new Set(["queued", "running", "paused"]);

const within = (v: number, min: number, max: number): boolean => Number.isInteger(v) && v >= min && v <= max;

/** A refusal of a request field, shape or range alike (control-plane spec §4.3; #254). */
const bad = (field: string, why: string): FinError => finError("INVALID_REQUEST", `media.thumbs: ${field}: ${why}`, { field }, "fin media thumbs <asset> --at <t>[,<t>…] | --strip");

function errorOf(job: JobView): FinError {
  const e = job.error;
  return e === undefined || e === null ? finError("JOB_FAILED", `the thumbnails job ended ${job.state}`, { job: job.id, state: job.state }) : finErrorRaw(e.code, e.message, e.details, e.fix);
}

export function makeThumbsService(deps: ThumbsServiceDeps): ThumbsService {
  const filesOf = (meta: EntryMeta): ReadonlyArray<{ readonly name: string; readonly bytes: number }> => meta.files.map((f) => ({ name: f.name, bytes: f.bytes }));

  const request = (owner: JobOwner, req: ThumbsRequest): Effect.Effect<ThumbsAnswer, FinError> =>
    Effect.gen(function* () {
      const strip = req.strip === true;
      if (strip === (req.at !== undefined)) return yield* Effect.fail(bad("at", "give `at` (times) or `strip`, not both and not neither"));
      if (req.at !== undefined) yield* attempt(async () => mediaThumbsCheck({ at: req.at }));
      if (strip && req.maxSide !== undefined) return yield* Effect.fail(bad("maxSide", "goes with `at`"));
      if (!strip && req.tileHeight !== undefined) return yield* Effect.fail(bad("tileHeight", "goes with `strip`"));
      if (req.at !== undefined && (req.at.length === 0 || req.at.length > MAX_THUMBS)) return yield* Effect.fail(bad("at", `1 to ${MAX_THUMBS} times`));
      // Canonical rationals (checked above) carry a sign only when negative.
      if (req.at?.some((t) => t.startsWith("-")) === true) return yield* Effect.fail(bad("at", "a time is not before 0"));
      if (req.maxSide !== undefined && !within(req.maxSide, MIN_THUMB_SIDE, MAX_THUMB_SIDE)) return yield* Effect.fail(bad("maxSide", `a whole number from ${MIN_THUMB_SIDE} to ${MAX_THUMB_SIDE}, not ${req.maxSide}`));
      if (req.tileHeight !== undefined && !within(req.tileHeight, MIN_TILE_HEIGHT, MAX_TILE_HEIGHT)) return yield* Effect.fail(bad("tileHeight", `a whole number from ${MIN_TILE_HEIGHT} to ${MAX_TILE_HEIGHT}, not ${req.tileHeight}`));
      const src = yield* deps.proxies.asset(req.projectId, req.asset, req.branch);
      const mode = strip ? { strip: { tileHeight: req.tileHeight ?? DEFAULT_TILE_HEIGHT } } : { thumbs: { times: [...(req.at ?? [])], maxSide: req.maxSide ?? DEFAULT_MAX_SIDE } };
      const cache = deps.cache();
      const proxy = cache === undefined ? null : yield* attempt(() => cache.currentProxy(src.fingerprint, [req.projectId]));
      const recorded = proxy?.media;
      const planned: ThumbsPlan =
        proxy == null || recorded?.video == null
          ? yield* Effect.gen(function* () {
              const original = yield* deps.proxies.source(req.projectId, req.asset, req.branch);
              const report = yield* deps.capabilities(owner);
              const { duration } = original;
              return yield* attempt(async () => mediaThumbsPlan({ fingerprint: src.fingerprint, mode, sourceCodec: original.sourceCodec as VideoCodec, decoders: decodersOf(report, original.sourceCodec), ...(duration === undefined ? {} : { duration }) }));
            })
          : yield* attempt(async () => mediaThumbsPlan({ fingerprint: src.fingerprint, mode, decoderClass: proxy.decoderClass, duration: recorded.duration }));
      const base = { asset: req.asset, mode: strip ? ("strip" as const) : ("thumbs" as const), key: planned.key };
      if (cache !== undefined) {
        const meta = yield* attempt(() => cache.lookup(planned.key));
        if (meta !== null) {
          yield* attempt(() => cache.serve(planned.key, [req.projectId]));
          return { ...base, state: "ready", cached: true, job: null, result: { files: filesOf(meta) } };
        }
      }
      const params: ThumbsParams = {
        fingerprint: src.fingerprint,
        asset: req.asset,
        mode: planned.mode,
        decoderClass: planned.decoderClass,
        key: planned.key,
        projectId: req.projectId,
        branch: src.branch,
        ...(src.display === undefined ? {} : { display: src.display }),
      };
      // Drawn on the pinned adapter (6D review S1), even when a proxy spared the report above.
      yield* beforeGpuJob(deps.capabilities, owner);
      const job = yield* deps.engine.submit(owner, { kind: MEDIA_THUMBS, params, project: req.projectId, priority: "normal", ...hostOf(src.tables) });
      if (!MAKING.has(job.state) && job.state !== "succeeded") return yield* Effect.fail(errorOf(job));
      if (req.wait === false) return { ...base, state: "making", cached: false, job: job.id };
      const [done] = yield* deps.engine.wait([job.id], { timeoutMs: PROXY_WAIT_MS }).pipe(
        Effect.mapError((e) => (e.code === "WAIT_TIMEOUT" ? finError(e.code, e.message, { ...(e.details as object), job: job.id }, "the thumbnails are still being made: fin wait <job>") : e)),
      );
      const view = done as JobView;
      if (view.state !== "succeeded") return yield* Effect.fail(errorOf(view));
      const meta = cache === undefined ? null : yield* attempt(() => cache.lookup(planned.key));
      return { ...base, state: "ready", cached: false, job: job.id, ...(meta === null ? {} : { result: { files: filesOf(meta) } }) };
    });

  return { request };
}

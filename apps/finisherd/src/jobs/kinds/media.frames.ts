// The `media.frames` kind (6B-2 plan Task 16, Decision 17; sub-project 6 spec §3.3, §7.2
// `frames`): an analysis frame feed of one project asset's original, by `fin-workers media`, cold,
// committed into the media cache as one entry.
// - A batch whose items are the entry's chunks (`"0"`, `"1"`, …, `params.chunks` as the host
//   planned them), so a crash keeps the chunks made: the engine retries with the params
//   restricted to the items it has not acknowledged (`only`), and the worker makes just those
//   and then `index.bin`, `feed.json` and `meta.json`.
// - Priority `normal`, `qos: normal`, cold, resources `["gpu"]` (the feed is computed on the GPU, OD4), memory
//   by the source's display size (`mediaBatchMemory`).
// - Identity (`dedupe`): the cache key, which carries the GPU's identity and the decoder class
//   (Decisions 14, 15). `rememberPoison`: a chunk that crashes the worker stays failed until the
//   key changes.
// - `prepare` writes the one-asset manifest (`ASSET_CHANGED` when the fingerprint moved), granting
//   the worker the original only, read only (OD5: **no proxy is listed**, so none can be read; an
//   offline original is the worker's `ORIGINALS_MISSING`), and what the capability report left
//   out (`extra.avoid`).
// - `onSucceeded`: the first chunk's error fails the job (a waiting caller sees the cause, an
//   `adapterChanged` refusal included); otherwise `out/<key>/` is checked (`feed.json`, `index.bin`
//   and the chunk files agree, review O3: `media/frames.ts`' `checkFeedEntry`) and committed by
//   `MediaCache.commit` (rename, then insert) for the project that asked; the job's result is the
//   feed's `FramesResult`.
import { realpath } from "node:fs/promises";
import { isAbsolute, join } from "node:path";
import type { FinError } from "@finisher/contracts";
import type { FramesParams } from "@finisher/core-types";
import type { MediaCache } from "@finisher/fin-node";
import { Effect } from "effect";
import { finError, toFinError } from "../../errors.ts";
import { avoidExtra } from "../../media/avoid.ts";
import { checkFeedEntry } from "../../media/frames-entry.ts";
import { mediaBatchMemory } from "../../media/memory.ts";
import type { ProjectRegistryShape } from "../../projects.ts";
import { jobDirs } from "../files.ts";
import { mkdirSafe } from "../fsafe.ts";
import type { KindSpec } from "../kinds.ts";
import type { MediaKindRegister } from "./media.look.ts";
import { mediaCombine, mediaJournal } from "./media.journal.ts";
import { outcomeOf } from "./media.proxy.ts";
import { bindInputs, INPUT_FILES } from "../materialiser.ts";
import { memoryCheck } from "../../media/table-memory.ts";

export const MEDIA_FRAMES = "media.frames";

/** The longest a feed job may take: 200,000 frames of a slow original, decoded in software. */
export const FRAMES_TIMEOUT_S = 6 * 3600;

export interface FramesKindDeps {
  readonly serverData: string;
  readonly projects: Pick<ProjectRegistryShape, "onBranch">;
  /** The media cache (`undefined` when it did not open: the commit is then `CACHE_IO`). */
  readonly cache: () => MediaCache | undefined;
  /** `<server-data>/jobs` (default: `join(serverData, "jobs")`). */
  readonly jobsRoot?: string;
  /** The cached `media.capabilities` answer: what it left out goes to the worker as `extra.avoid`. */
  readonly report?: () => unknown;
}

/** The job's items: one per chunk. */
export function framesItems(p: FramesParams): string[] {
  return Array.from({ length: p.chunks }, (_, i) => String(i));
}

/** `["media.frames", key]`: one job per cache entry. */
export function framesDedupe(p: FramesParams): string {
  return JSON.stringify([MEDIA_FRAMES, p.key]);
}

const invalid = (field: string, why: string): FinError => finError("JOB_PARAMS_INVALID", `params.${field}: ${why}`, { field }, "ask for a frame feed through media.frames");


/** The paths `prepare` granted (7C `KindSpec.reads`): the original only. */

/** `media.frames` v1. */
export function mediaFramesKind(deps: FramesKindDeps): KindSpec<FramesParams, unknown> {
  const root = deps.jobsRoot ?? join(deps.serverData, "jobs");
  return {
    kind: MEDIA_FRAMES,
    version: 1,
    family: "media",
    scopes: ["project.read"],
    resources: () => ["gpu"],
    warm: false,
    defaultPriority: "normal",
    qos: "normal",
    timeoutS: FRAMES_TIMEOUT_S,
    stallS: 600,
    maxAttempts: 2,
    batch: { items: framesItems, restrict: (p, items) => ({ ...p, only: [...items] }), combine: mediaCombine },
    dedupe: framesDedupe,
    journal: mediaJournal,
    rememberPoison: true,
    memory: (p) => mediaBatchMemory(p.display),
    // A frame reader and its table copied (`thumbs_source.rs`).
    memoryCheck: memoryCheck("media.frames", { frames: 1, copies: 1 }),
    files: () => [
      { name: "in/manifest.json", mode: "read" as const },
      ...INPUT_FILES,
      { name: "out/", mode: "write" as const },
    ],
    prepare: (ctx) =>
      Effect.gen(function* () {
        const p = ctx.job.params;
        if (p.projectId == null) return yield* Effect.fail(invalid("projectId", "required"));
        const dirs = jobDirs(root, ctx.job.id);
        yield* Effect.tryPromise({ try: () => mkdirSafe(dirs.job, "in"), catch: toFinError });
        const asset = p.source.asset;
        // The roots the prepare resolved under, for the materialiser (#327).
        let roots: string | undefined;
        const done = yield* deps.projects.onBranch<{ rev: number; fingerprint: string; legacy: Readonly<Record<string, string>> }>(p.projectId, p.branch ?? "main", (engine, branch, r) =>
          ((roots = r), engine.prepareAssetJob(branch, asset, join(dirs.job, "in"))),
        );
        if (done.fingerprint !== p.source.fingerprint) {
          return yield* Effect.fail(finError("ASSET_CHANGED", `asset ${asset} changed since the frame feed was asked for`, { asset, reason: "fingerprint" }, "ask again"));
        }
        // The original only (OD5): no `attachProxies`, so the manifest lists no proxy.
        yield* bindInputs(ctx, { projectId: p.projectId, ...(roots === undefined ? {} : { roots }), legacy: done.legacy });
        return { extra: { rev: done.rev, ...avoidExtra(deps.report?.()) } };
      }),
    onSucceeded: (ctx) =>
      Effect.gen(function* () {
        const p = ctx.job.params;
        for (const item of framesItems(p)) {
          const failed = outcomeOf(ctx.items, item);
          if (failed !== undefined) return yield* Effect.fail(failed);
        }
        const cache = deps.cache();
        if (cache === undefined) {
          return yield* Effect.fail(finError("CACHE_IO", "the media cache is not open", { reason: "io" }, "check the volume that holds the server data, then restart finisherd"));
        }
        const out = join(jobDirs(root, ctx.job.id).job, "out");
        const result = yield* Effect.tryPromise({ try: () => checkFeedEntry(join(out, p.key), p), catch: toFinError });
        yield* Effect.tryPromise({ try: () => cache.commit(out, p.key, p.projectId == null ? [] : [p.projectId]), catch: toFinError });
        return { ...(ctx.result as object), result };
      }),
  };
}

/** Registers the kind given `projects.onBranch` and `proxy` (#230 plan Task 8; the order is `media.register.ts`'s). */
export const register: MediaKindRegister = (registry, deps) => {
  const { onBranch } = deps.projects;
  if (onBranch !== undefined && deps.proxy !== undefined) registry.registerKind(mediaFramesKind({ ...deps, report: deps.proxy.report, cache: deps.proxy.cache, projects: { onBranch } }));
};

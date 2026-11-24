// The `media.previewFrames` kind (6F plan Task 19, Decision 22; sub-project 6 spec §12): preview
// frames by `fin-workers media` (`preview_frames.rs`), each a lossless WebP committed into the
// media cache as its own `preview` entry `out/<key>/`.
// - Warm and interactive like `media.look` (proxies only for untrusted input, so cold under a
//   sandbox as a look is), timeout 10 s. No pool: a `gpu` pool (one slot) would queue a scrub
//   frame behind an export or a proxy for minutes; the look's rule is kept.
// - Identity (`dedupe`): the project and the keys (each key covers the plan, the selection, the
//   size and the plan's assets).
// - `prepare` is the look's: `prepareMediaJob` writes the snapshot and the manifest and computes
//   the plan samples (handed over as `extra.planSamples`; the worker refuses a plan that differs,
//   and a key it does not compute again, `PLAN_MISMATCH`), the passing SVG checks, the `1080`
//   proxies the cache holds (pinned `job:<id>` for the job's life, released by the wiring's end
//   hook) and what the capability report left out (`extra.avoid`).
// - `onSucceeded`: each frame's entry is committed by `MediaCache.commit` (its `meta.json` and
//   file verified, the key recomputed) for the project that asked; the RPC answers the files.
import { realpath } from "node:fs/promises";
import { isAbsolute, join } from "node:path";
import type { FinError } from "@finisher/contracts";
import type { PreviewFramesParams, PreviewFramesResult } from "@finisher/core-types";
import type { MediaCache } from "@finisher/fin-node";
import { Effect } from "effect";
import { finError, toFinError } from "../../errors.ts";
import { avoidExtra } from "../../media/avoid.ts";
import { type SvgChecks, writeLookSvgChecks } from "../../media/svg-check.ts";
import { type TemplateChecks, writeLookTemplateChecks } from "../../media/template-check.ts";
import { noteTemplateSizeSkips } from "../../media/template-size-check.ts";
import type { ProjectRegistryShape } from "../../projects.ts";
import { jobDirs } from "../files.ts";
import { mkdirSafe } from "../fsafe.ts";
import type { KindSpec } from "../kinds.ts";
import { mediaJournal } from "./media.journal.ts";

export const MEDIA_PREVIEW_FRAMES = "media.previewFrames";

/** Decision 22: an interactive frame, or nothing. */
export const PREVIEW_TIMEOUT_S = 10;

export interface PreviewFramesKindDeps {
  readonly serverData: string;
  readonly projects: Pick<ProjectRegistryShape, "prepareMediaJob">;
  /** The media cache (`undefined` when it did not open: the commit is then `CACHE_IO`). */
  readonly cache: () => MediaCache | undefined;
  /** `<server-data>/jobs` (default: `join(serverData, "jobs")`). */
  readonly jobsRoot?: string;
  /** The cached `media.capabilities` answer: what it left out goes to the worker as `extra.avoid`. */
  readonly report?: () => unknown;
  /** The passing `media.svgCheck`s a frame may draw (none without). */
  readonly svgChecks?: Pick<SvgChecks, "staged" | "font" | "lookPass" | "ensure">;
  /** The passing `media.templateCheck`s a frame may load (none without; 6D Decision 17). */
  readonly templateChecks?: Pick<TemplateChecks, "staged" | "passing" | "ensure">;
  /** Notes each project a frame was prepared for (`retireClosedLooks`: it opens sources warm, as a look). */
  readonly looked?: { note(projectId: string): void };
}

/** `["media.previewFrames", project, keys]`: one job per set of entries. */
export function previewFramesDedupe(p: PreviewFramesParams): string {
  return JSON.stringify([MEDIA_PREVIEW_FRAMES, p.projectId ?? null, p.keys]);
}

const invalid = (field: string, why: string): FinError => finError("JOB_PARAMS_INVALID", `params.${field}: ${why}`, { field }, "ask for preview frames through media.previewFrames");

async function canonical(paths: ReadonlyArray<string>): Promise<string[]> {
  const out = new Set<string>();
  for (const p of paths) {
    if (!isAbsolute(p)) continue;
    try {
      out.add(await realpath(p));
    } catch {
      // Missing or unreadable: not granted (the worker reports it).
    }
  }
  return [...out].sort();
}

function readsOf(extra: unknown): ReadonlyArray<string> {
  const reads = (extra as { reads?: unknown } | null | undefined)?.reads;
  return Array.isArray(reads) ? reads.filter((r): r is string => typeof r === "string") : [];
}

/** `media.previewFrames` v1. */
export function mediaPreviewFramesKind(deps: PreviewFramesKindDeps): KindSpec<PreviewFramesParams, PreviewFramesResult> {
  const root = deps.jobsRoot ?? join(deps.serverData, "jobs");
  return {
    kind: MEDIA_PREVIEW_FRAMES,
    version: 1,
    family: "media",
    scopes: ["project.read"],
    resources: [],
    warm: true,
    defaultPriority: "interactive",
    qos: "normal",
    timeoutS: PREVIEW_TIMEOUT_S,
    stallS: PREVIEW_TIMEOUT_S,
    maxAttempts: 2,
    files: [
      { name: "in/snapshot.json", mode: "read" },
      { name: "in/manifest.json", mode: "read" },
      { name: "in/svg-checks.json", mode: "read" },
      { name: "in/template-checks.json", mode: "read" },
      { name: "out/", mode: "write" },
    ],
    dedupe: previewFramesDedupe,
    journal: mediaJournal,
    prepare: (ctx) =>
      Effect.gen(function* () {
        const p = ctx.job.params;
        if (p.projectId == null) return yield* Effect.fail(invalid("projectId", "required"));
        if (p.branch == null) return yield* Effect.fail(invalid("branch", "required"));
        const projectId = p.projectId;
        const dirs = jobDirs(root, ctx.job.id);
        const inDir = join(dirs.job, "in");
        yield* Effect.tryPromise({ try: () => mkdirSafe(dirs.job, "in"), catch: toFinError });
        deps.looked?.note(projectId);
        const done = yield* deps.projects.prepareMediaJob(projectId, p.branch, p.timeline, p.at.map(String), inDir, join(deps.serverData, "fonts"), undefined);
        yield* Effect.tryPromise({ try: () => writeLookSvgChecks(inDir, deps.svgChecks), catch: toFinError });
        yield* Effect.tryPromise({ try: () => writeLookTemplateChecks(inDir, deps.templateChecks), catch: toFinError });
        const cache = deps.cache();
        const proxyFiles = cache === undefined ? [] : yield* Effect.tryPromise({ try: () => cache.attachProxies(inDir, `job:${ctx.job.id}`, [projectId]), catch: toFinError });
        const reads = yield* Effect.promise(() => canonical([...(done.sources ?? []), ...proxyFiles, join(deps.serverData, "fonts")]));
        return { extra: { planSamples: done.planSamples, rev: done.rev, reads, ...avoidExtra(deps.report?.()) } };
      }),
    reads: readsOf,
    onSucceeded: (ctx) =>
      Effect.gen(function* () {
        const p = ctx.job.params;
        const cache = deps.cache();
        if (cache === undefined) {
          return yield* Effect.fail(finError("CACHE_IO", "the media cache is not open", { reason: "io" }, "check the volume that holds the server data, then restart finisherd"));
        }
        const frames = ctx.result.frames;
        // The keys are the host's own; the worker's answer only says the entries are there.
        if (frames.length !== p.keys.length || frames.some((f, i) => f.key !== p.keys[i])) {
          return yield* Effect.fail(finError("JOB_FAILED", "the worker answered other entries than it was asked for", { keys: p.keys.length }));
        }
        // #238: a template skipped for its size class has that class checked, unwaited.
        yield* Effect.promise(() => noteTemplateSizeSkips(join(jobDirs(root, ctx.job.id).job, "in"), ctx.result.skipped, deps.templateChecks).catch(() => undefined));
        const out = join(jobDirs(root, ctx.job.id).job, "out");
        const projects = p.projectId == null ? [] : [p.projectId];
        for (const key of p.keys) yield* Effect.tryPromise({ try: () => cache.commit(out, key, projects), catch: toFinError });
        return ctx.result;
      }),
  };
}

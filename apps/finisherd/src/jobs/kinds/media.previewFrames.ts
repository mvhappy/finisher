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
//   hook) and what the capability report left out (`extra.avoid`). A job submitted `WHILE_OPEN`
//   (#1148, a `project.list` poster's frame) is prepared on the engine open now and fails
//   `ENGINE_CLOSED` when there is none: it never brings back a project a person closed.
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
import { marksByAt, type PreviewRetry } from "../../media/preview-retry.ts";
import { noteTemplateSizeSkips } from "../../media/template-size-check.ts";
import type { LookTemplateJobs, LookTemplateListing } from "../../media/template-size-wait.ts";
import type { ProjectRegistryShape } from "../../projects.ts";
import { jobDirs } from "../files.ts";
import { mkdirSafe } from "../fsafe.ts";
import type { KindSpec } from "../kinds.ts";
import type { MediaKindDeps, MediaKindRegister } from "./media.look.ts";
import { mediaJournal } from "./media.journal.ts";
import { bindInputs, INPUT_FILES, rootsJsonOf } from "../materialiser.ts";
import { lookTables } from "../../media/prepared-tables.ts";
import { LOOK_FRAMES_OPEN, memoryCheck } from "../../media/table-memory.ts";

export const MEDIA_PREVIEW_FRAMES = "media.previewFrames";

/** Decision 22: an interactive frame, or nothing. */
export const PREVIEW_TIMEOUT_S = 10;

export interface PreviewFramesKindDeps {
  readonly serverData: string;
  readonly projects: Pick<ProjectRegistryShape, "prepareMediaJob"> & Partial<Pick<ProjectRegistryShape, "rootsOf" | "whileOpen">>;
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
  /** What each preview's `prepare` listed, which its size questions trust (#238). */
  readonly templateJobs?: Pick<LookTemplateJobs, "listed">;
  /** Marks the entries of frames whose template waits for a check (#238 review B1, F5, `preview-retry.ts`). */
  readonly previewRetry?: Pick<PreviewRetry, "settle">;
  /** Notes each project a frame was prepared for (`retireClosedLooks`: it opens sources warm, as a look). */
  readonly looked?: { note(projectId: string): void };
}

/**
 * The submitter's state (`SubmitSpec.host`, never a client's) of a job prepared only while its
 * project is open (#1148): between its submit and its prepare the project may have been closed,
 * and the server's own frame must not open it again. `params.branch` is then a branch id.
 */
export const WHILE_OPEN = { whileOpen: true } as const;
const whileOpen = (host: unknown): boolean => (host as { readonly whileOpen?: unknown } | null | undefined)?.whileOpen === true;

/** `["media.previewFrames", project, keys]`: one job per set of entries (a `WHILE_OPEN` one apart: its prepare differs). */
export function previewFramesDedupe(p: PreviewFramesParams, host?: unknown): string {
  return JSON.stringify([MEDIA_PREVIEW_FRAMES, p.projectId ?? null, p.keys, ...(whileOpen(host) ? ["whileOpen"] : [])]);
}

const invalid = (field: string, why: string): FinError => finError("JOB_PARAMS_INVALID", `params.${field}: ${why}`, { field }, "ask for preview frames through media.previewFrames");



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
      ...INPUT_FILES,
      { name: "in/svg-checks.json", mode: "read" },
      { name: "in/template-checks.json", mode: "read" },
      { name: "out/", mode: "write" },
    ],
    dedupe: previewFramesDedupe,
    journal: mediaJournal,
    // As a look's (`media.look.ts`): a warm worker's earlier sources make passing no guarantee.
    memoryCheck: memoryCheck(MEDIA_PREVIEW_FRAMES, { frames: 1, framesOpen: LOOK_FRAMES_OPEN, frameBudget: true }),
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
        const projects = whileOpen(ctx.host) ? deps.projects.whileOpen : deps.projects;
        if (projects === undefined) return yield* Effect.fail(invalid("projectId", "this server prepares no job for an open project only"));
        const done = yield* projects.prepareMediaJob(projectId, p.branch, p.timeline, p.at.map(String), inDir, join(deps.serverData, "fonts"), undefined);
        const cache = deps.cache();
        if (cache !== undefined) yield* Effect.tryPromise({ try: () => cache.attachProxies(inDir, `job:${ctx.job.id}`, [projectId]), catch: toFinError });
        // Under the roots the prepare resolved under (#654); a registry without them: its current ones.
        const roots = done.roots ?? rootsJsonOf(deps.projects.rootsOf?.(projectId));
        yield* bindInputs(ctx, {
          projectId,
          ...(roots === undefined ? {} : { roots }),
          legacy: done.legacy ?? {},
          fontCache: join(deps.serverData, "fonts"),
          ...(cache?.root === undefined ? {} : { cacheRoot: cache.root }),
        });
        // The SVG and template checks read their originals through the binding.
        yield* Effect.tryPromise({ try: () => writeLookSvgChecks(inDir, deps.svgChecks), catch: toFinError });
        const listed = (l: LookTemplateListing) => deps.templateJobs?.listed(ctx.job.id, l);
        yield* Effect.tryPromise({ try: () => writeLookTemplateChecks(inDir, deps.templateChecks, listed), catch: toFinError });
        // Its sources' sample counts, for the memory preflight after `prepare` (#224).
        const tables = yield* Effect.tryPromise({ try: () => lookTables(inDir), catch: toFinError });
        return { extra: { planSamples: done.planSamples, rev: done.rev, ...avoidExtra(deps.report?.()), ...tables } };
      }),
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
        // Once committed (this request serves it), the entry of a frame whose template waits for a
        // check is marked to be drawn again once the check is decided; any other's mark is cleared
        // (`preview-retry.ts`).
        const retry = deps.previewRetry;
        if (retry !== undefined) {
          const marks = marksByAt(ctx.result.skipped);
          for (const f of frames) yield* Effect.promise(() => retry.settle(f.key, marks.get(JSON.stringify(f.at))).catch(() => undefined));
        }
        return ctx.result;
      }),
  };
}

/** What `register` hands `mediaPreviewFramesKind`, or `undefined` without `proxy` (#230 plan Task 8; pinned by `media-kinds-pin.test.ts`). */
export function previewFramesKindDeps(deps: MediaKindDeps): PreviewFramesKindDeps | undefined {
  if (deps.proxy === undefined) return undefined;
  const retry = deps.proxy.previewRetry === undefined ? {} : { previewRetry: deps.proxy.previewRetry };
  return { ...deps, report: deps.proxy.report, ...retry, cache: deps.proxy.cache };
}

/** Registers the kind given `proxy` (6F Task 19) (#230 plan Task 8; the order is `media.register.ts`'s). */
export const register: MediaKindRegister = (registry, deps) => {
  const k = previewFramesKindDeps(deps);
  if (k !== undefined) registry.registerKind(mediaPreviewFramesKind(k));
};

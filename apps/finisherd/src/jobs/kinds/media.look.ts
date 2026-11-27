// The `media` family and the `media.look` kind (6A plan Task 12; sub-project 6 spec §3.3).
// The worker is `fin-workers media` (Task 11). Around it:
// - `prepare` makes the job's `in/`, then asks the project's engine to write `snapshot.json`,
//   `manifest.json` and `params.json` there (`Engine.prepareMediaJob`), and passes the plan
//   hashes it computed to the worker as `extra.planSamples`, and the backends the capability
//   report left out as `extra.avoid` (`media/avoid.ts`);
// - `onSucceeded` puts each `out/<outName>-<i>.png` in its final place with `commitJobOutput`
//   (`fin-shm::commit_output_copy`) one file at a time, before 5C deletes the job directory.
//   The worker is warm: it has answered and is idle, but it is alive and may hold the file
//   open, so nothing is renamed out of its reach: the bytes of the checked handle are copied
//   into a temporary file the host creates beside the destination and that is renamed over it
//   (review B1). The name of every destination is built from the host's own params and plan
//   samples (`p.at[i]`, `extra.planSamples[i]`), never from what the worker's answer says
//   (review B2). The result names the rev drawn: the snapshot `prepare` wrote (`extra.rev`),
//   which may be past the params' `rev` (#688).
// - With `agents.frames` withholding frames for the project when the frames are moved (#365,
//   `media/held-frames.ts`): a look naming no folder goes to the server-only held folder, never
//   `workspace/shared/look/`, and an agent's look naming one (an agent or MCP owner, or the
//   `agentOut` mark `media/look.ts` leaves in the host state) fails `EXPORT_DESTINATION
//   {reason: framesWithheld}` before anything is moved. A rerun after a crash takes a frame the
//   earlier run already moved from wherever it went (the held folder or the workspace's), so a
//   setting changed in between neither loses it nor moves it.
import { realpath, stat } from "node:fs/promises";
import { basename, dirname, isAbsolute, join, relative, sep } from "node:path";
import { actsForAgent, type FinError, type JobView } from "@finisher/contracts";
import type { LookFrame, LookParams, LookResult, LookSource } from "@finisher/core-types";
import { commitJobOutput } from "@finisher/fin-node";
import { Effect } from "effect";
import { finError, finErrorRaw, toFinError } from "../../errors.ts";
import type { JobEngine } from "../api.ts";
import type { ProjectRegistryShape } from "../../projects.ts";
import { jobDirs } from "../files.ts";
import { mkdirSafe } from "../fsafe.ts";
import { type KindRegistry, type KindSpec, type MemoryRule, projectOfJob } from "../kinds.ts";
import { inside, LOOK_DIR, lookDestination } from "../../media/destination.ts";
import { heldFramesDir, heldLookDestination, heldOutRefused, isAgentOut, sweepHeldFrames } from "../../media/held-frames.ts";
import { generationKey, preparedRev } from "../../media/head-host.ts";
import { avoidExtra } from "../../media/avoid.ts";
import type { ShaderCache } from "../../media/shader-cache.ts";
import { type SvgChecks, writeLookSvgChecks } from "../../media/svg-check.ts";
import { type TemplateChecks, writeLookTemplateChecks } from "../../media/template-check.ts";
import { noteTemplateSizeSkips } from "../../media/template-size-check.ts";
import { type LookTemplateJobs, type LookTemplateListing, templateSizeOnCall } from "../../media/template-size-wait.ts";
import type { PreviewRetry } from "../../media/preview-retry.ts";
import { mediaJournal } from "./media.journal.ts";
import type { MatteKindDeps } from "./media.matteEncode.ts";
import type { SvgCheckKindDeps } from "./media.svgCheck.ts";
import type { MediaProbeWorker } from "../../media/probe-worker.ts";
import type { TemplateCheckKindDeps } from "./media.templateCheck.ts";
import { MEDIA_PREVIEW_FRAMES, PREVIEW_TIMEOUT_S } from "./media.previewFrames.ts";
import { MEDIA_RENDER, RENDER_STALL_S, RENDER_TIMEOUT_S } from "./media.render.ts";
import type { RenderHooks } from "../../media/render-hooks.ts";
import type { ProxyKindDeps } from "./media.proxy.ts";
import { bindInputs, INPUT_FILES, type JobInputMaterialiser, localJobInputMaterialiser, rootsJsonOf } from "../materialiser.ts";
import { forClient, isBusy, ORIGINAL_FS } from "../../media/original-fs.ts";
import { lookTables } from "../../media/prepared-tables.ts";
import { LOOK_FRAMES_OPEN, memoryCheck } from "../../media/table-memory.ts";

export const MEDIA_FAMILY = "media";
export const MEDIA_LOOK = "media.look";

// Moved to `media/destination.ts` (6E Task 8b, shared with exports); kept here for importers.
export { LOOK_DIR, lookDestination } from "../../media/destination.ts";

/**
 * The `interactive:media` group's limit (kept by 6B-1, Decision 18: a deviation from
 * spec §14's interactive row for the warm frame cache; batch kinds use `media/memory.ts`). A warm worker keeps up to 8 open sources, each with up
 * to 64 decoded frames (about 200 MB per 1080p source), the GPU's staging and the PNGs being
 * encoded: half the RAM, at most 6 GiB (Decision 20's rule shape).
 */
export const MEDIA_MEMORY: MemoryRule = { ramFraction: 0.5, capMiB: 6144 };

/** A look's longest side in pixels (`LOOK_MAX_SIDE` in `fin-media`). */
export const LOOK_MAX_SIDE = 8192;

/** The largest PNG `onSucceeded` moves: 8192 × 8192 RGBA8, uncompressed. */
export const MAX_FRAME_BYTES = LOOK_MAX_SIDE * LOOK_MAX_SIDE * 4 + (1 << 20);

export interface MediaKindDeps {
  /** Notes each project a look was prepared for (`retireClosedLooks`). */
  readonly looked?: LookedProjects;
  /** `<server-data>`: the jobs root and the font cache are below it. */
  readonly serverData: string;
  /** The project registry's reads: the engine call and the folder a project lives in. */
  readonly projects: Pick<ProjectRegistryShape, "prepareMediaJob" | "dirOf"> & Partial<Pick<ProjectRegistryShape, "onBranch" | "snapshot" | "commit" | "txGet" | "branches" | "ensure" | "resolveBranch" | "rootsOf" | "on">>;
  /** The durable auth store `media.matteEncode` checks its caller's credential against. */
  readonly credentials?: MatteKindDeps["credentials"];
  /** `<server-data>/jobs` (default: `join(serverData, "jobs")`, which `ensureJobsRoot` makes). */
  readonly jobsRoot?: string;
  /** The libraries' roots (5D; every library in v1): what a confined warm media worker may read beside its project's `sources/`. */
  readonly libraryRoots?: () => ReadonlyArray<string>;
  /** How the family's jobs get their inputs (#327); absent: the local materialiser. */
  readonly materialiser?: JobInputMaterialiser;
  /** `media.proxy`'s cache and capability report (6B-1 Task 14); absent: the kind is not registered. */
  readonly proxy?: Pick<ProxyKindDeps, "cache" | "report"> & { readonly checking?: (codec: string) => ReadonlyArray<string>; readonly previewRetry?: PreviewRetry };
  /** The GPU shader cache media workers read (spec 6 §26.7 answer 8); absent: none, and no `media.shaderCache`. */
  readonly shaderCache?: ShaderCache;
  /** `media.svgCheck`'s verdicts (6D Decision 13); absent: no `media.svgCheck`, and a look draws no SVG. */
  readonly svgChecks?: Pick<SvgChecks, "staged" | "font" | "lookPass" | "ensure">;
  /** Tests shorten `media.svgCheck`'s limits. */
  readonly svgCheckLimits?: Pick<SvgCheckKindDeps, "timeoutS" | "memory">;
  /** `media.probe` for a file over the in-process sample limit (the matte's probe; MEDIAIO-2 part 2). */
  readonly mediaProbes?: MediaProbeWorker;
  /** `media.templateCheck`'s verdicts (6D Decisions 17, 27 and 29); absent: no `media.templateCheck`, and a look loads no template. */
  readonly templateChecks?: Pick<TemplateChecks, "staged" | "passing" | "ensure"> & Partial<Pick<TemplateChecks, "stagePath" | "discard" | "checkSized">>;
  /** What each look's and preview's `prepare` listed, which their size questions trust (#238; `template-size-wait.ts`). */
  readonly templateJobs?: LookTemplateJobs;
  /** Tests shorten `media.templateCheck`'s limits. */
  readonly templateCheckLimits?: Pick<TemplateCheckKindDeps, "timeoutS" | "memory">;
  /** `media.render`'s `PostRender` binder (6E Task 13); absent: no hooks fire. */
  readonly renderHooks?: RenderHooks;
  /** The start-up sweep of export commit temporaries, which every export commit waits for. */
  readonly exportsSwept?: Promise<unknown> | undefined;
  /**
   * Whether `agents.frames` withholds frames for a project now (#365, `media/held-frames.ts`),
   * asked when a look's frames are moved; absent: never (the server wires `framesHeld`).
   */
  readonly framesHeld?: (projectId: string) => boolean;
}

/** A media kind's own registration, holding its condition (#230 plan Task 8; ordered by `media.register.ts`). */
export type MediaKindRegister = (registry: KindRegistry, deps: MediaKindDeps) => void;

/** The job's params as the kind reads them: `LookParams`, whose pins the submitter must set. */
export type LookJobParams = LookParams;

const invalid = (field: string, why: string): FinError => finError("JOB_PARAMS_INVALID", `params.${field}: ${why}`, { field }, "submit a media.look with its project, branch and rev");

/**
 * The `(project, branch, generation, rev, timeline, at, size, out, originals)` a look is: equal
 * looks coalesce. The generation is the branch's when the handler read `rev` (its host state,
 * `generationKey`): after a rewind the branch may reach the same rev with other contents, and a
 * look there must not join a job of the earlier one (#688: `fin look` marks what it drew as read).
 * An agent's look naming a folder (`agentOut` in its host state, #365) keys apart, so it never
 * joins an unmarked job, whose folder the job would not refuse once frames are withheld.
 */
export function lookDedupe(p: LookJobParams, host?: unknown): string | undefined {
  if (p.projectId == null || p.branch == null || p.rev == null) return undefined;
  const key = [p.projectId, p.branch, generationKey(host), p.rev, p.timeline, p.at, p.size ?? null, p.outName, p.outDir ?? null, p.originals === true];
  return JSON.stringify(isAgentOut(host) ? [...key, "agentOut"] : key);
}

const RATIONAL = /^-?\d{1,38}(?:\/\d{1,38})?$/;
const PLAN_HASH = /^[0-9a-f]{64}$/;

/**
 * `<timeline>-<n>_<d>-<w>x<h>-<plan hash, 8 hex>.png` (Decision 7), `….-proxy.png` for a frame
 * read from a proxy. The size and the source are in the name because the plan hash covers
 * neither: two looks of the same times at different sizes, or from a proxy and from the
 * original, into one folder must keep both files.
 */
export function finalName(timeline: string, at: string, size: { readonly width: number; readonly height: number }, plan: string, source: LookSource = "original"): string {
  if (!RATIONAL.test(at)) throw finError("JOB_FAILED", "a frame time is not a rational number", { at });
  for (const side of [size.width, size.height]) {
    if (!Number.isSafeInteger(side) || side < 1 || side > LOOK_MAX_SIDE) throw finError("JOB_FAILED", "a frame size is not a pixel count", { width: size.width, height: size.height });
  }
  if (!PLAN_HASH.test(plan)) throw finError("JOB_FAILED", "a frame's plan hash is not a BLAKE3 digest", { plan });
  const [n, d] = at.split("/");
  const safe = timeline.replace(/[^A-Za-z0-9_-]/g, "_");
  return `${safe}-${n}_${d ?? "1"}-${size.width}x${size.height}-${plan.slice(0, 8)}${source === "proxy" ? "-proxy" : ""}.png`;
}

/** `err` with the held folder `dir` (server data, #365) unnamed in its message and details: a job's error reaches an agent owner too. */
function scrubHeld(err: FinError, dir: string | undefined): FinError {
  if (dir === undefined) return err;
  const details = JSON.stringify(err.details ?? {});
  const inJson = JSON.stringify(dir).slice(1, -1);
  if (!err.message.includes(dir) && !details.includes(inJson)) return err;
  const hide = (s: string, what: string) => s.split(what).join("<held frames>");
  return finErrorRaw(err.code, hide(err.message, dir), JSON.parse(hide(details, inJson)) as unknown, err.fix);
}

/** A file `fin-shm` refused, with the job directory's absolute path made job-relative. */
function refusal(e: unknown, jobDir: string): FinError {
  const err = toFinError(e);
  const file = (err.details as { file?: unknown } | undefined)?.file;
  if (typeof file !== "string") return err;
  const rel = inside(file, jobDir) ? relative(jobDir, file).split(sep).join("/") : "<outside the job directory>";
  return finErrorRaw(err.code, err.message.split(file).join(rel), { ...(err.details as object), file: rel }, err.fix);
}

const exists = (path: string): Promise<boolean> =>
  ORIGINAL_FS.stat(path).then(
    (s) => s.isFile(),
    // A stalled volume (#218) is no absent file: the caller fails `MEDIA_BUSY`, naming no host path.
    (e: unknown) => (isBusy(e) ? Promise.reject(forClient(e)) : false),
  );

/**
 * A confined warm media worker's read roots (plan 7C Decision 19): its project's `sources/` and
 * the libraries' roots, canonical, each resolved under the shared limiter for originals (#218: a
 * library on a stalled volume never holds the loop or a pool thread past its deadline); the font
 * cache (server data) as it is. A root that does not resolve is left out; a job reading below it
 * then runs cold.
 */
export async function mediaWarmReads(deps: Pick<MediaKindDeps, "projects" | "libraryRoots" | "serverData">, job: JobView): Promise<ReadonlyArray<string>> {
  const project = projectOfJob(job);
  const dir = project === undefined ? undefined : deps.projects.dirOf(project);
  const originals = [...(dir === undefined ? [] : [join(dir, "sources")]), ...(deps.libraryRoots?.() ?? [])];
  // The font cache too: `prepare` lists it in every job's reads (Task 12 review S1).
  const resolved = await Promise.all([...originals.map((r) => ORIGINAL_FS.realpath(r).catch(() => undefined)), realpath(join(deps.serverData, "fonts")).catch(() => undefined)]);
  return resolved.filter((r): r is string => r !== undefined);
}

/**
 * The warm keys of the `media` family's workers that may hold `projectId`'s sources open, which
 * a project's close retires (`retireClosedLooks`): its own (a confined worker's key is
 * `<project>/…`) and the shared unconfined one (key `""`). Without it a warm `media.look` worker
 * keeps the closed project's proxy files open until it idles out (`WARM_IDLE_S`), and on
 * Windows the cache cannot move a held entry's folder to its trash, so gc keeps the entry.
 */
export const mediaWarmOf =
  (projectId: string) =>
  (key: string): boolean =>
    key === "" || key.startsWith(`${projectId}/`);

/**
 * The projects a `media.look` job was prepared for since their last close (`media.look` is the
 * one warm media kind that opens a project's sources): a close of a project that ran no look
 * leaves the shared warm worker alone.
 */
export class LookedProjects {
  readonly #ids = new Set<string>();
  note(projectId: string): void {
    this.#ids.add(projectId);
  }
  /** Whether `projectId` ran a look since it was last taken; forgets it. */
  take(projectId: string): boolean {
    return this.#ids.delete(projectId);
  }
}

/** On `projectId`'s close: its look workers retire (`mediaWarmOf`), if it ran a look. Never throws. */
export function retireClosedLooks(engine: Pick<JobEngine, "retireWarm">, looked: LookedProjects, projectId: string, log: (message: string) => void): void {
  try {
    if (looked.take(projectId)) engine.retireWarm(MEDIA_FAMILY, mediaWarmOf(projectId));
  } catch (e) {
    log(`finisherd: the warm media workers of closed project ${projectId} did not retire: ${toFinError(e).message}`);
  }
}

/** The `media` family (`fin-workers media`; `--warm` is appended by the engine). */
export function registerMediaFamily(
  registry: KindRegistry,
  deps?: Pick<MediaKindDeps, "projects" | "libraryRoots" | "serverData" | "shaderCache" | "materialiser" | "proxy" | "templateChecks" | "templateJobs">,
): void {
  const shaders = deps?.shaderCache;
  const checks = deps?.templateChecks;
  const jobs = deps?.templateJobs;
  // The local materialiser unless the server binds another (a cell's, #327). The kinds hand it
  // what they hold (the roots their prepare resolved under, the caches); these are fallbacks.
  const rootsOf = deps?.projects.rootsOf;
  const materialiser =
    deps?.materialiser ??
    localJobInputMaterialiser({ ...(rootsOf === undefined ? {} : { rootsOf }), ...(deps?.proxy === undefined ? {} : { cache: deps.proxy.cache }) });
  registry.registerFamily({
    family: MEDIA_FAMILY,
    profile: "worker",
    materialiser,
    ...(deps === undefined ? {} : { warmReads: (job: JobView) => mediaWarmReads(deps, job) }),
    // The shared shader cache's files and Mesa's variables (spec 6 §26.7 answer 8).
    ...(shaders === undefined ? {} : { spawnExtras: (tmp: string) => shaders.spawn(tmp) }),
    program: { binary: "fin-workers", args: [MEDIA_FAMILY] },
    memory: { interactive: MEDIA_MEMORY, batch: MEDIA_MEMORY },
    // 5C clears a worker's environment; `FIN_GPU` picks the backend family (`software` for CI),
    // `FIN_GPU_ADAPTER` the adapter by identity (6D: set from the first capability answer unless
    // the operator set it), and the Vulkan loader's ICD variables the driver (a host with only a
    // user-space one, 6B-1 Task 14; the worker profile grants the files they name).
    env: ["FIN_GPU", "FIN_GPU_ADAPTER", "VK_ICD_FILENAMES", "VK_DRIVER_FILES", "VK_ADD_DRIVER_FILES"],
    // The kinds the worker may send as `diag` (Task 14); the journal sink records them.
    diagKinds: ["media.capabilities", "render.stats"],
    // A look's or an export's wait for a template's size class (#238, `template-size-wait.ts`).
    ...(checks === undefined || jobs === undefined
      ? {}
      : {
          onCall: templateSizeOnCall({
            checks,
            jobs,
            kinds: {
              [MEDIA_LOOK]: { timeoutS: LOOK_TIMEOUT_S, stallS: LOOK_STALL_S },
              [MEDIA_PREVIEW_FRAMES]: { timeoutS: PREVIEW_TIMEOUT_S, stallS: PREVIEW_TIMEOUT_S },
              // An export's backstop to its preflight's sized check (6E Task 19): checked directly.
              [MEDIA_RENDER]: { timeoutS: RENDER_TIMEOUT_S, stallS: RENDER_STALL_S, run: "direct" },
            },
          }),
        }),
  });
}

/** A look's time and stall limits (s). */
export const LOOK_TIMEOUT_S = 60;
export const LOOK_STALL_S = 30;

/** `media.look` v1: frames of a timeline at some times, as PNGs in the project's workspace. */
export function mediaLookKind(deps: MediaKindDeps): KindSpec<LookJobParams, LookResult> {
  const root = deps.jobsRoot ?? join(deps.serverData, "jobs");
  return {
    kind: MEDIA_LOOK,
    version: 1,
    family: MEDIA_FAMILY,
    scopes: ["project.read"],
    resources: [],
    warm: true,
    defaultPriority: "interactive",
    qos: "normal",
    timeoutS: LOOK_TIMEOUT_S,
    stallS: LOOK_STALL_S,
    maxAttempts: 2,
    files: [
      { name: "in/snapshot.json", mode: "read" },
      { name: "in/manifest.json", mode: "read" },
      ...INPUT_FILES,
      { name: "in/svg-checks.json", mode: "read" },
      { name: "in/template-checks.json", mode: "read" },
      { name: "out/", mode: "write" },
    ],
    dedupe: lookDedupe,
    journal: mediaJournal,
    // A frame reader of each source (a proxy's table copied), at most 8 open, through the open
    // cache's frames. A warm worker may still hold up to 8 sources and their frames from earlier
    // jobs, so passing is no guarantee; the workers' limits stay the backstop.
    memoryCheck: memoryCheck(MEDIA_LOOK, { frames: 1, framesOpen: LOOK_FRAMES_OPEN, frameBudget: true }),
    prepare: (ctx) =>
      Effect.gen(function* () {
        const p = ctx.job.params;
        if (p.projectId == null) return yield* Effect.fail(invalid("projectId", "required"));
        if (p.branch == null) return yield* Effect.fail(invalid("branch", "required"));
        const dirs = jobDirs(root, ctx.job.id);
        yield* Effect.tryPromise({ try: () => mkdirSafe(dirs.job, "in"), catch: toFinError });
        deps.looked?.note(p.projectId);
        // `in/params.json` is the worker's params: no destination (#327).
        const { planSamples: _, ...request } = lookWorkerParams(p);
        const done = yield* deps.projects.prepareMediaJob(
          p.projectId,
          p.branch,
          p.timeline,
          p.at.map(String),
          join(dirs.job, "in"),
          join(deps.serverData, "fonts"),
          JSON.stringify(request),
        );
        // The proxies the cache holds for the manifest's assets (6B-1 Task 16), pinned for this
        // job's life (released when it ends: `releaseLookPins`) and serving the project (a hit:
        // it reaches them and pins them while open). A look of originals lists none; a cache that
        // is down lists none.
        const projectId = p.projectId;
        const cache = p.originals === true ? undefined : deps.proxy?.cache();
        if (cache !== undefined) yield* Effect.tryPromise({ try: () => cache.attachProxies(join(dirs.job, "in"), `job:${ctx.job.id}`, [projectId]), catch: toFinError });
        // The originals, font files, proxies and the font cache, bound where they are and granted
        // to the worker per file (plan 7C Task 7; #327).
        // Under the roots the prepare resolved under (#654); a registry without them: its current ones.
        const roots = done.roots ?? rootsJsonOf(deps.projects.rootsOf?.(projectId));
        yield* bindInputs(ctx, {
          projectId,
          ...(roots === undefined ? {} : { roots }),
          legacy: done.legacy ?? {},
          fontCache: join(deps.serverData, "fonts"),
          ...(cache?.root === undefined ? {} : { cacheRoot: cache.root }),
        });
        // Read through the binding, the SVGs a look may draw: those with a passing
        // `media.svgCheck` (6D Decision 13), each with the pass for the faces its project pins when
        // one is kept (#275).
        yield* Effect.tryPromise({ try: () => writeLookSvgChecks(join(dirs.job, "in"), deps.svgChecks), catch: toFinError });
        // The templates it may load: those with a passing `media.templateCheck` of their bytes.
        const listed = (l: LookTemplateListing) => deps.templateJobs?.listed(ctx.job.id, l);
        yield* Effect.tryPromise({ try: () => writeLookTemplateChecks(join(dirs.job, "in"), deps.templateChecks, listed), catch: toFinError });
        // What the capability report left out, which the worker must not open (6B-1 Task 8
        // review round 2): for originals and proxies alike.
        // Its sources' sample counts, for the memory preflight after `prepare` (#224).
        const tables = yield* Effect.tryPromise({ try: () => lookTables(join(dirs.job, "in")), catch: toFinError });
        return { extra: { planSamples: done.planSamples, rev: done.rev, ...avoidExtra(deps.proxy?.report()), ...tables } };
      }),
    // The destination is the host's (`onSucceeded` moves the frames there): never the worker's.
    workerParams: lookWorkerParams,
    onSucceeded: (ctx) =>
      Effect.tryPromise({
        try: async (): Promise<LookResult> => {
          const p = ctx.job.params;
          // The rev drawn: the snapshot `prepare` wrote when the job ran, never the worker's (#688).
          const rev = preparedRev(ctx.extra);
          const dir = p.projectId == null ? undefined : deps.projects.dirOf(p.projectId);
          if (dir === undefined) throw finError("PROJECT_NOT_FOUND", `project ${p.projectId ?? ""} is not open`, { projectId: p.projectId ?? null }, "open the project and look again");
          // `agents.frames` as it is now (#365): withheld, the server-only folder, and no folder an agent names.
          const held = deps.framesHeld?.(p.projectId!) === true;
          if (held && p.outDir != null && (actsForAgent(ctx.job.owner) || isAgentOut(ctx.host))) throw heldOutRefused(p.outDir);
          const dest = held && p.outDir == null ? await heldLookDestination(deps.serverData, p.projectId!) : await lookDestination(dir, p.outDir, [deps.serverData]);
          // A rerun's other default folder, where the earlier run may have moved a frame (module docs).
          const other = async (): Promise<string | undefined> => {
            if (p.outDir != null) return undefined;
            try {
              return held ? join(await ORIGINAL_FS.realpath(dir), ...LOOK_DIR) : await realpath(heldFramesDir(deps.serverData, p.projectId!));
            } catch {
              return undefined;
            }
          };
          const jobDir = jobDirs(root, ctx.job.id).job;
          // #238: a template skipped for its size class has that class checked, unwaited.
          await noteTemplateSizeSkips(join(jobDir, "in"), ctx.result.skipped, deps.templateChecks).catch(() => undefined);
          const samples = planSamplesOf(ctx.extra);
          const name = new RegExp(`^${p.outName}-(\\d+)\\.png$`);
          const frames: LookFrame[] = [];
          for (const [position, f] of ctx.result.frames.entries()) {
            // The worker's own name for the file, `<outName>-<i>.png`, is all of its answer that
            // is believed: the time, the plan hash, the size (when named) and the destination come from the host's.
            const i = Number(name.exec(f.file)?.[1] ?? Number.NaN);
            if (!Number.isSafeInteger(i) || i !== position || i >= p.at.length) throw finError("JOB_FAILED", "the worker named an output file oddly", { file: f.file });
            const at = String(p.at[i]);
            const want = samples[i];
            if (!PLAN_HASH.test(f.plan) || f.plan !== want) {
              throw finError("PLAN_MISMATCH", "the worker's frame does not carry the plan the host sampled", { frame: i, reason: PLAN_HASH.test(f.plan) ? "hash" : "malformed" });
            }
            // The size drawn is the named one (the host's own param), else the timeline's
            // resolution, which only the worker's frame says: it is checked as a pixel count.
            if (p.size != null && (f.width !== p.size.width || f.height !== p.size.height)) {
              throw finError("JOB_FAILED", "the worker drew a frame at another size than the one asked for", { frame: i });
            }
            if (f.source !== "proxy" && f.source !== "original") throw finError("JOB_FAILED", "the worker did not say where a frame was read from", { frame: i });
            const to = join(dest, finalName(p.timeline, at, { width: f.width, height: f.height }, f.plan, f.source));
            if (dirname(to) !== dest) throw finError("JOB_FAILED", "a frame's destination is outside its folder", { frame: i });
            let file = to;
            try {
              await commitJobOutput(join(jobDir, "out", f.file), to, MAX_FRAME_BYTES, true);
            } catch (e) {
              const err = scrubHeld(refusal(e, jobDir), held && p.outDir == null ? dest : undefined);
              // A rerun after a crash: this file was moved by the run before, here or (the setting
              // changed since) to the other default folder.
              if (!(ctx.rerun && (err.details as { reason?: unknown })?.reason === "missing")) throw err;
              if (!(await exists(to))) {
                const alt = await other();
                if (alt === undefined || !(await exists(join(alt, basename(to))))) throw err;
                file = join(alt, basename(to));
              }
            }
            frames.push({ ...f, at, file });
          }
          if (held && p.outDir == null) await sweepHeldFrames(deps.serverData, { projectId: p.projectId! });
          const { rev: _worker, ...drawn } = ctx.result;
          return { ...drawn, frames, rev };
        },
        catch: toFinError,
      }),
  };
}

/** Registers `media.look` (the family is `registerMediaFamily`'s; #230 plan Task 8). */
export const register: MediaKindRegister = (registry, deps) => registry.registerKind(mediaLookKind(deps));

/** A look's params as its worker gets them: no destination (`outDir`, the host's: #327). */
export function lookWorkerParams(p: LookJobParams): Omit<LookJobParams, "outDir"> {
  const { outDir: _outDir, ...rest } = p;
  return rest;
}

/** The plan hashes `prepare` computed, in `at` order (`extra.planSamples`). */
function planSamplesOf(extra: unknown): ReadonlyArray<string> {
  const samples = (extra as { planSamples?: ReadonlyArray<{ blake3?: unknown }> } | null | undefined)?.planSamples;
  if (!Array.isArray(samples)) throw finError("JOB_FAILED", "the job lost the plan samples its prepare computed", {});
  return samples.map((s) => String(s.blake3));
}

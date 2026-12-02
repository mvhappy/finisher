// The `media.render` kind (6E plan Task 13; Decisions 1, 13, 16–19; sub-project 6 spec §9):
// an export or a QA render of a range of a timeline, rendered by `fin-workers media`, cold.
// - Priority and QoS `normal`; pools `gpu` and `hwenc` when the export's first video encoder is
//   hardware, else `gpu` and `cpu` (`exportVideoHardware`, Decision 1); memory by the frame
//   rendered (`renderMemory`: a fixed template's, else `params.resolution`, else the larger
//   rule); 12 h overall, a stall after 600 s without progress (every phase
//   reports it, Decision 12); two attempts, **not resumable** (Owner question 3): a crash restarts
//   from frame 0 in an emptied `out/`, a server stop ends the job `JOB_INTERRUPTED`, and a pause
//   lets a running export finish. Identity (`dedupe`): the project, branch, rev, timeline, range,
//   template (name, version, pack), purpose and destination.
// - `prepare` (every attempt: its encoder plan follows that attempt's pools) makes `in/` and asks
//   the project's engine for the inputs at the rev preflight checked (`Engine.prepareRenderJob`: the facts re-checked, originals only, the plan samples,
//   the audio plan, the commit's size cap). The worker reads exactly the originals, font files and
//   font cache the materialiser bound (#327), never a proxy, never the destination (`workerParams`),
//   and the passing SVG and template checks `prepare` lists (`in/svg-checks.json`,
//   `in/template-checks.json`, 6E Task 19, as a look's); a template's size class they do not cover
//   is asked of the host mid-job and checked directly (`template-size-wait.ts`).
// - `onSucceeded` (after the worker exited; at least once, rerun after a server stop) commits the
//   worker's `out/<outName>` to the destination (Decision 16): a destination already holding the
//   reported file (size and BLAKE3) answers the report at once and removes a leftover output (the
//   idempotence check); else the file is checked under fin-shm's rules with the cap and demuxed
//   against the report (`checkExportOutput`: `PLAN_MISMATCH {reason: exportReport}`; a file over
//   the in-process sample limit is checked by a cold `media.exportCheck` worker within the hook's
//   bound less the copy's share and some room, `exportCheckBudgetMs`, #778), the
//   destination recorded for the temporaries sweep (`<server-data>/media/exports.json`), and the
//   file renamed into place, or copied when `out/` and the destination are on two devices, never
//   over an existing file unless `overwrite`, landing `0644 & !umask`. A volume with neither a
//   no-replace rename nor hard links is `EXPORT_DESTINATION {reason: notWritable}` (never a
//   check-then-rename). The idempotence hash and the copy stop when the hook is interrupted
//   (one `CommitCancel`). Its bound scales with the file: 60 s plus the
//   size cap at 10 MB/s (`hookTimeoutS`). `PostRender` fires once per job (`media/render-hooks.ts`).
//   The report answered names the destination as Decision 17 does (`{external, name|path}`).
import { realpath, stat, unlink } from "node:fs/promises";
import { hostname } from "node:os";
import { dirname, isAbsolute, join, relative, sep } from "node:path";
import type { FinError } from "@finisher/contracts";
import type { ExportReport, FormatTemplate, RenderParams, RenderResult } from "@finisher/core-types";
import { checkExportOutput, CommitCancel, commitJobOutput, exportCommitBound, exportEntryExists, exportFileMatches, exportVideoHardware } from "@finisher/fin-node";
import { Effect } from "effect";
import { finError, finErrorRaw, toFinError } from "../../errors.ts";
import { explainChecking } from "../../media/encoder-quality.ts";
import { exportDestination, inside, readExportRecord, recordExport } from "../../media/destination.ts";
import { avoidExtra } from "../../media/avoid.ts";
import { deadlineIn, type Deadline } from "../../media/deadline.ts";
import { inProcessLimit, type MediaProbeWorker } from "../../media/probe-worker.ts";
import { BATCH_MEMORY_LARGE, mediaBatchMemory } from "../../media/memory.ts";
import type { RenderHooks } from "../../media/render-hooks.ts";
import { type SvgChecks, writeLookSvgChecks } from "../../media/svg-check.ts";
import { type TemplateChecks, writeLookTemplateChecks } from "../../media/template-check.ts";
import type { LookTemplateJobs, LookTemplateListing } from "../../media/template-size-wait.ts";
import type { ProjectRegistryShape } from "../../projects.ts";
import { jobDirs } from "../files.ts";
import { mkdirSafe } from "../fsafe.ts";
import type { KindSpec, MemoryRule, PoolName } from "../kinds.ts";
import { mediaJournal, mediaObject } from "./media.journal.ts";
import type { MediaKindDeps, MediaKindRegister } from "./media.look.ts";
import { bindInputs, INPUT_FILES } from "../materialiser.ts";
import { forClient, isBusy, ORIGINAL_FS } from "../../media/original-fs.ts";
import { memoryCheck, RENDER_FRAMES_OPEN } from "../../media/table-memory.ts";

export const MEDIA_RENDER = "media.render";

/** The longest an export may take (Decision 18: the job's own bound; `fin render` follows it). */
export const RENDER_TIMEOUT_S = 12 * 3600;

/** No progress for this long is a stall (Decision 12: every phase reports at most every 250 ms). */
export const RENDER_STALL_S = 600;

/** The slowest destination a commit is given time for: a Wi-Fi SMB share (Decision 16). */
export const COMMIT_FLOOR_BYTES_PER_S = 10_000_000;

/** The hook bound before the copy's share (Decision 16). */
export const COMMIT_BASE_S = 60;

/** What a commit keeps, besides the copy's share, for its steps after the export's check (#778). */
export const EXPORT_CHECK_ROOM_MS = 15_000;

/**
 * How long, from the hook's start, a worker's check of an export of `bytes` over the in-process
 * sample limit may take (#778): the hook's bound (`renderHookTimeoutS`, which scales with the
 * export's size cap) less the copy's share of these bytes at 10 MB/s and
 * [`EXPORT_CHECK_ROOM_MS`]; at least the base bound less that room (45 s; the bound counts the size
 * cap, which `bytes` is at most, unless the 12 h cap cut it). Past it the commit fails
 * `WAIT_TIMEOUT`; nothing is committed.
 */
export function exportCheckBudgetMs(p: RenderParams, bytes: number): number {
  const left = renderHookTimeoutS(p) * 1000 - Math.ceil(bytes / COMMIT_FLOOR_BYTES_PER_S) * 1000;
  return Math.max(COMMIT_BASE_S * 1000, left) - EXPORT_CHECK_ROOM_MS;
}

export interface RenderKindDeps {
  /** `<server-data>`: the jobs root, the font cache, the export record, protected from every destination. */
  readonly serverData: string;
  /** `ensure` opens a project not open here (the registry's `app.db` index): a rerun after a restart commits before any client reopened it (#863). */
  readonly projects: Pick<ProjectRegistryShape, "onBranch" | "dirOf"> & Partial<Pick<ProjectRegistryShape, "ensure">>;
  /** `<server-data>/jobs` (default: `join(serverData, "jobs")`). */
  readonly jobsRoot?: string;
  /** The cached capability answer (v2): the encoder choice, the preflight in `prepare`, `extra.avoid`. */
  readonly report?: () => unknown;
  /** The encoders of a codec whose check is running or about to, when only hardware ones encode it (`CapabilitiesCache.checking`): a `notQualified` refusal says so. */
  readonly checking?: (codec: string) => ReadonlyArray<string>;
  /** `PostRender`'s binder (absent: no hooks). */
  readonly hooks?: RenderHooks;
  /** The start-up sweep of commit temporaries (`sweepExportTemporaries`): every commit waits for it. */
  readonly swept?: Promise<unknown>;
  /** A path's device (tests stub it to take the copy path on one volume). */
  readonly devOf?: (path: string) => Promise<bigint>;
  /** The OS the commit runs on (`process.platform`; tests take Windows' rules on Linux). */
  readonly platform?: NodeJS.Platform;
  /** The cold check of an export over the in-process sample limit (#778); absent: the in-process refusal stands. */
  readonly mediaProbes?: Pick<MediaProbeWorker, "exportCheck">;
  /** 6E Task 19: the SVGs an export may draw (`in/svg-checks.json`, as a look's); absent: none, so each refuses. */
  readonly svgChecks?: Pick<SvgChecks, "lookPass" | "ensure">;
  /** The templates it may load (`in/template-checks.json`); absent: none, so each refuses. */
  readonly templateChecks?: Pick<TemplateChecks, "passing" | "ensure">;
  /** What the job's size questions trust (`template-size-wait.ts`), recorded at `prepare`. */
  readonly templateJobs?: Pick<LookTemplateJobs, "listed">;
}

/**
 * `checkExportOutput` of the worker's file at `from`, an export over the in-process sample limit
 * checked by `probes`' worker within `deadline` (#778).
 */
export function checkExport(probes: RenderKindDeps["mediaProbes"], from: string, report: ExportReport, cap: number, deadline: Deadline, projectId?: string): Effect.Effect<void, FinError> {
  return Effect.tryPromise({ try: () => checkExportOutput(from, report, cap), catch: toFinError }).pipe(
    Effect.catch((refused) => {
      const worker = probes?.exportCheck;
      if (worker === undefined || !inProcessLimit(refused)) return Effect.fail(refused);
      return worker(from, report, refused, { deadline, ...(projectId === undefined ? {} : { projectId }) });
    }),
  );
}

const invalid = (field: string, why: string): FinError => finError("JOB_PARAMS_INVALID", `params.${field}: ${why}`, { field }, "submit a media.render through fin render");

/** `(project, branch, rev, timeline, from, to, template, purpose, destination)`: equal exports coalesce. */
export function renderDedupe(p: RenderParams): string | undefined {
  const t = p.template;
  return JSON.stringify([MEDIA_RENDER, p.projectId, p.branch, p.rev, p.timeline, String(p.from), String(p.to), t.name, t.version, p.pack?.id ?? null, p.pack?.version ?? null, p.purpose, p.out ?? null, p.overwrite === true, p.confine ?? null]);
}

/** The template's frame, when it fixes one (`size: timeline` takes the timeline's, unknown here). */
export function templateFrame(t: FormatTemplate): { readonly width: number; readonly height: number } | undefined {
  return typeof t.video.size === "object" ? t.video.size.fixed : undefined;
}

/**
 * The job's memory rule (6B-1 Decision 18's shapes, by the frame rendered): a fixed template's
 * frame, else the timeline's resolution the params carry (a `size: timeline` template renders
 * it); with neither known, the larger rule (a 4K timeline must not get the smaller one).
 */
export function renderMemory(p: RenderParams): MemoryRule {
  const frame = templateFrame(p.template) ?? p.resolution ?? undefined;
  return frame === undefined ? BATCH_MEMORY_LARGE : mediaBatchMemory(frame);
}

/**
 * The commit hook's bound (Decision 16): 60 s plus an upper bound of the file's size cap at
 * 10 MB/s (`exportCommitBound`: from the params alone, since `prepare` and `resourceHealthy` read
 * it too, before the timeline's size is known; the range's frames are counted at `params.rate`, so
 * the bound holds below 1 fps too), at most the job's own 12 h.
 */
export function renderHookTimeoutS(p: RenderParams): number {
  const bound = exportCommitBound(p.template, p.from, p.to, p.rate ?? null);
  return Math.min(RENDER_TIMEOUT_S, COMMIT_BASE_S + Math.ceil(bound / COMMIT_FLOOR_BYTES_PER_S));
}

/** The pools (Decision 1): `hwenc` for a hardware video encoder, else `cpu`; `gpu` always. */
export function renderResources(p: RenderParams, caps: unknown): ReadonlyArray<PoolName> {
  let hw = false;
  try {
    hw = exportVideoHardware(p.template, p.purpose, (caps ?? null) as never);
  } catch {
    // A template no encoder serves: `prepare` refuses it.
  }
  return hw ? ["gpu", "hwenc"] : ["gpu", "cpu"];
}

/** What `prepare` keeps for the attempts and the commit. */
interface RenderExtra {
  readonly planSamples: unknown;
  readonly audioPlan: string;
  readonly rev: number;
  readonly sizeCap: number;
}

/** A render's params as its worker gets them: no destination (`out`, the host's: #327). */
export function renderWorkerParams(p: RenderParams): Omit<RenderParams, "out"> {
  const { out: _out, ...rest } = p;
  return rest;
}

/** `ORIGINALS_MISSING` as the prepare answers it (`render_inputs.rs`). */
function originalsMissing(assets: ReadonlyArray<{ asset: string; reason: string }>): FinError {
  return finError(
    "ORIGINALS_MISSING",
    `${assets.length} original(s) the export needs cannot be read`,
    { assets: [...assets] },
    "put the originals back where the project expects them (a proxy never stands in for an original in an export), then run `fin render` again",
  );
}

function extraOf(extra: unknown): RenderExtra {
  const e = (extra ?? {}) as Partial<RenderExtra>;
  if (typeof e.sizeCap !== "number" || !Number.isSafeInteger(e.sizeCap) || e.sizeCap <= 0) throw finError("JOB_FAILED", "the job lost the size cap its prepare computed", {});
  return e as RenderExtra;
}


const HEX = /^[0-9a-f]{64}$/;

/** The worker's report, shaped enough to be held against the file. */
function reportOf(result: unknown): ExportReport {
  const r = (result as { report?: Partial<ExportReport> } | null | undefined)?.report;
  if (r === undefined || r === null || typeof r !== "object" || !Number.isSafeInteger(r.bytes) || (r.bytes as number) < 0 || typeof r.blake3 !== "string" || !HEX.test(r.blake3)) {
    throw finError("JOB_FAILED", "the worker's answer is not an export report", {});
  }
  return r as ExportReport;
}

/** A refusal of the commit as the export's (`EXPORT_DESTINATION` for what the destination did), the job directory made job-relative. */
export function commitError(e: unknown, jobDir: string, file: ExportReport["file"], confined = true): FinError {
  const err = toFinError(e);
  const d = (err.details ?? {}) as { reason?: unknown; file?: unknown; cleanup?: unknown };
  if (err.code === "SHM_REFUSED" && d.reason === "exists") {
    return finError("EXPORT_DESTINATION", "a file appeared at the export's destination; it is not replaced", { reason: "exists", file }, "choose another --out, or pass --overwrite");
  }
  if (err.code === "SHM_REFUSED" && d.reason === "unsupported") {
    return finError(
      "EXPORT_DESTINATION",
      "the destination's file system can neither rename without replacing nor make hard links, so the export cannot be committed there without risking a file that appears meanwhile",
      { reason: "notWritable", file },
      "export to a local folder, or pass --overwrite to replace whatever is there",
    );
  }
  if (err.code === "SHM_REFUSED" && d.reason === "replaceUnsupported") return REPLACE_UNSUPPORTED(file);
  if (err.code === "SHM_REFUSED" && d.reason === "escapes") {
    // fin-shm says when something it made could not be removed (`details.cleanup`).
    const tail = d.cleanup === "failed" ? "something it made could not be removed and may remain" : "nothing was written";
    return confined
      ? finError("EXPORT_DESTINATION", `the export's folder left the project (a link in its place) after its checks; ${tail}`, { reason: "protected", file }, "export to a folder of the project")
      : finError("EXPORT_DESTINATION", `the export's folder changed (a link in its place) after its checks; ${tail}`, { reason: "protected", file }, "choose another --out");
  }
  if (err.code === "SHM_REFUSED" && d.reason === "noSpace") {
    return finError("EXPORT_DESTINATION", "the destination's volume is full", { reason: "space", file }, "free space where the export goes, or choose another --out");
  }
  if (typeof d.file !== "string") return err;
  const rel = inside(d.file, jobDir) ? relative(jobDir, d.file).split(sep).join("/") : "<the destination>";
  return finErrorRaw(err.code, err.message.split(d.file).join(rel), { ...(err.details as object), file: rel }, err.fix);
}

/** Windows, any export with `--overwrite` and a file there: refused until plan 6E Batch G runs the confined commit's replace on a host (#1057 ruling). */
const REPLACE_UNSUPPORTED = (file: ExportReport["file"]): FinError =>
  finError("EXPORT_DESTINATION", "an export does not replace a file on Windows yet", { reason: "exists", file }, "remove the existing file or export under a new name");

/** The device of `path`, or of its nearest existing ancestor (a confined commit's folder is made by fin-shm, after this). */
const defaultDevOf = async (path: string): Promise<bigint> => {
  for (let cur = path; ; cur = dirname(cur)) {
    try {
      // The destination is the user's folder (a share, a NAS): under the shared limiter (#218).
      return (await ORIGINAL_FS.call(cur, () => stat(cur, { bigint: true }))).dev;
    } catch (e) {
      if ((e as { code?: unknown }).code !== "ENOENT" || dirname(cur) === cur) throw e;
    }
  }
};

const durationS = (d: string): number => {
  const [n, den] = String(d).split("/");
  return Number(n) / Number(den ?? "1");
};

/** `media.render` v1. */
export function mediaRenderKind(deps: RenderKindDeps): KindSpec<RenderParams, RenderResult> {
  const root = deps.jobsRoot ?? join(deps.serverData, "jobs");
  const devOf = deps.devOf ?? defaultDevOf;
  return {
    kind: MEDIA_RENDER,
    version: 1,
    family: "media",
    scopes: ["project.read"],
    resources: (p) => renderResources(p, deps.report?.()),
    warm: false,
    defaultPriority: "normal",
    qos: "normal",
    timeoutS: RENDER_TIMEOUT_S,
    stallS: RENDER_STALL_S,
    maxAttempts: 2,
    memory: renderMemory,
    // Two phases, the larger counted: each source's audio readers as its submitter counted its
    // mix's pools; then frame readers of the sources open at once (through the open cache's
    // frames) and the export it verifies.
    memoryCheck: memoryCheck("media.render", { frames: 1, audio: 1, framesOpen: RENDER_FRAMES_OPEN, frameBudget: true, phases: true }),
    files: [
      { name: "in/snapshot.json", mode: "read" },
      { name: "in/manifest.json", mode: "read" },
      ...INPUT_FILES,
      { name: "in/svg-checks.json", mode: "read" },
      { name: "in/template-checks.json", mode: "read" },
      { name: "out/", mode: "write" },
    ],
    dedupe: renderDedupe,
    // The destination is the host's (`onSucceeded` commits there): never the worker's (#327).
    workerParams: renderWorkerParams,
    journal: mediaJournal,
    hookTimeoutS: renderHookTimeoutS,
    // Every attempt plans by its own pools (`ctx.resources`): a retry or a restart re-resolves
    // them from a newer answer, and the plan must not keep a hardware encoder without `hwenc`
    // (6E Task 31 review). At the same rev `prepare` reads the same facts and rewrites `in/`.
    prepareEachAttempt: true,
    prepare: (ctx) =>
      Effect.gen(function* () {
        const p = ctx.job.params;
        if (p.projectId == null) return yield* Effect.fail(invalid("projectId", "required"));
        const dirs = jobDirs(root, ctx.job.id);
        const inDir = join(dirs.job, "in");
        yield* Effect.tryPromise({ try: () => mkdirSafe(dirs.job, "in"), catch: toFinError });
        const caps = deps.report?.();
        // The roots the prepare resolved under, for the materialiser (#327).
        let roots: string | undefined;
        const done = yield* deps.projects.onBranch<{ rev: number; planSamples: unknown; audioPlan: string; legacy: Readonly<Record<string, string>>; sizeCap: number; qualified?: unknown; software?: unknown }>(p.projectId, p.branch, (engine, branch, r) =>
          // It reads the originals' facts again on the libuv pool: one place under the limiter for originals (#218).
          ORIGINAL_FS.call(
            `the render inputs of job ${ctx.job.id}`,
            () =>
              ((roots = r), engine).prepareRenderJob(r, branch, p.rev, p.timeline, String(p.from), String(p.to), inDir, {
                fontCache: join(deps.serverData, "fonts"),
                paramsJson: JSON.stringify(renderWorkerParams(p)),
                capsJson: caps === undefined ? null : JSON.stringify(caps),
                // The pools came from an earlier answer: without an `hwenc` slot the plan keeps no hardware encoder (6E Task 31).
                hardware: ctx.resources?.includes("hwenc") === true,
              }),
            { kind: "batch", mark: false },
          ),
        ).pipe(Effect.mapError((e) => (deps.checking === undefined ? e : explainChecking(e, deps.checking))));
        // The originals, font files and the font cache (captions draw from it, Task 19), bound. An
        // original not there fails here, never in the worker: the prepare's preflight refuses one
        // already gone when it re-reads the facts; the binding catches one gone since (#654).
        const bound = yield* bindInputs(ctx, { projectId: p.projectId, ...(roots === undefined ? {} : { roots }), legacy: done.legacy, fontCache: join(deps.serverData, "fonts") });
        const gone = bound.absent.filter((a) => a.input.startsWith("asset:")).map((a) => ({ asset: a.input.slice("asset:".length), reason: "missing" }));
        if (gone.length > 0) return yield* Effect.fail(originalsMissing(gone));
        // Read through the binding, the SVGs and templates it may draw (Task 19, as a look's):
        // those with a passing check of their bytes, which the preflight ran; the listing is what
        // the job's size questions trust.
        yield* Effect.tryPromise({ try: () => writeLookSvgChecks(inDir, deps.svgChecks), catch: toFinError });
        const listed = (l: LookTemplateListing) => deps.templateJobs?.listed(ctx.job.id, l);
        yield* Effect.tryPromise({ try: () => writeLookTemplateChecks(inDir, deps.templateChecks, listed), catch: toFinError });
        const extra: RenderExtra = { planSamples: done.planSamples, audioPlan: done.audioPlan, rev: done.rev, sizeCap: done.sizeCap };
        // What the capability report left out, which the worker must not open (6B-1 Task 8), and
        // the hardware encoders the chooser took as qualified, the only ones it may open, and the
        // ones it took as software by the answer's row (6E Task 31).
        return { extra: { ...extra, ...avoidExtra(caps), qualified: done.qualified ?? [], ...(done.software === undefined ? {} : { software: done.software }) } };
      }),
    onSucceeded: (ctx) => {
      // The worker check's budget (#778) runs from the hook's start.
      const started = Date.now();
      return Effect.gen(function* () {
        const p = ctx.job.params;
        const jobDir = jobDirs(root, ctx.job.id).job;
        const report = yield* Effect.try({ try: () => reportOf(ctx.result), catch: toFinError });
        const extra = yield* Effect.try({ try: () => extraOf(ctx.extra), catch: toFinError });
        if (deps.swept !== undefined) yield* Effect.promise(() => deps.swept as Promise<unknown>);
        // A rerun after a restart (Decision 16) comes before any client reopened the project: it is
        // opened here, from the server's own index, as `prepare`'s `onBranch` opens it (#863).
        const ensure = deps.projects.ensure;
        if (deps.projects.dirOf(p.projectId) === undefined && ensure !== undefined) {
          yield* ensure(p.projectId).pipe(Effect.mapError((e) => notCommitted(p.projectId, e)));
        }
        const dir = deps.projects.dirOf(p.projectId);
        if (dir === undefined) return yield* Effect.fail(notCommitted(p.projectId));
        // The destination's rules (Decision 17); "exists" is decided below. Neither an agent's
        // export nor a person's makes folders by path (#1057): `exportDestination` pins the real
        // root (the project root inside the project, else the nearest existing folder) and its
        // identity, and fin-shm walks and creates missing folders from that handle without
        // following links, then moves the file relative to the walked folder handle.
        const confined = p.confine === "project";
        const dest = yield* Effect.tryPromise({
          try: () => exportDestination(dir, p.out, p.purpose, `${p.timeline}-${p.template.name}`, true, [deps.serverData], { confine: confined, pin: true }),
          catch: toFinError,
        });
        if (dest.problem !== undefined) {
          return yield* Effect.fail(finError("EXPORT_DESTINATION", `the export cannot be written there: ${dest.problem}`, { reason: dest.problem, file: dest.file }, "choose another --out"));
        }
        const c = dest.confined;
        if (c === undefined) return yield* Effect.fail(finError("INTERNAL", "an export destination came back without its pinned folder", {}));
        const confineOpts = { confineRoot: c.root, confineRootId: c.rootId };
        const win32 = (deps.platform ?? process.platform) === "win32";
        const from = join(jobDir, "out", p.outName);
        // The worker's `media` (diagnostics on) is kept: this answer replaces the result, and
        // `job.done`'s `media` is read from it (`mediaJournal`, Task 16).
        const answer: RenderResult = { report: { ...report, file: dest.file }, ...(mediaObject((ctx.result as { media?: unknown } | null | undefined)?.media) as Pick<RenderResult, "media">) };
        // Idempotence (Decision 16): opened strictly relative to the pinned root (no-follow walk,
        // #1057) so a swapped parent cannot redirect the hash check into a protected folder.
        const cancel = new CommitCancel();
        const committed = yield* Effect.tryPromise({
          try: () => exportFileMatches(c.path, report.bytes, report.blake3, cancel, confineOpts),
          catch: (e) => commitError(e, jobDir, dest.file, confined),
        }).pipe(Effect.onInterrupt(() => Effect.sync(() => cancel.cancel())));
        if (committed) {
          yield* Effect.promise(() => unlink(from).catch(() => undefined));
          yield* Effect.promise(() => postRenderOnce(deps, ctx.job, c.path, answer.report, c));
          return answer;
        }
        const exists = () =>
          Effect.tryPromise({
            try: () => ORIGINAL_FS.call(dirname(c.path), () => exportEntryExists(c.path, confineOpts)),
            catch: (e) => (isBusy(e) ? toFinError(forClient(e)) : commitError(e, jobDir, dest.file, confined)),
          });
        if (!p.overwrite && (yield* exists())) {
          return yield* Effect.fail(finError("EXPORT_DESTINATION", "a file is at the export's destination; it is not replaced", { reason: "exists", file: dest.file }, "choose another --out, or pass --overwrite"));
        }
        // On Windows no export replaces a file until plan 6E Batch G runs the confined commit's
        // replace on a host (#1057 ruling, `windows-test-runs.md`): an `--overwrite` onto a file
        // fails fast here, before any work is written, and the commit is made with `noReplace`
        // so a file that arrives meanwhile is refused atomically, not replaced.
        const winNoReplace = p.overwrite === true && win32;
        if (winNoReplace && (yield* exists())) {
          return yield* Effect.fail(REPLACE_UNSUPPORTED(dest.file));
        }
        const checkBy = deadlineIn(exportCheckBudgetMs(p, report.bytes) - (Date.now() - started));
        yield* checkExport(deps.mediaProbes, from, report, extra.sizeCap, checkBy, p.projectId).pipe(Effect.mapError((e) => commitError(e, jobDir, dest.file, confined)));
        const prior = (yield* Effect.promise(() => readExportRecord(deps.serverData))).find((e) => e.job === ctx.job.id);
        yield* Effect.tryPromise({
          try: () => recordExport(deps.serverData, { job: ctx.job.id, path: c.path, root: c.root, rootId: c.rootId, host: hostname(), pid: process.pid, ...(prior?.postRender === true ? { postRender: true } : {}) }),
          catch: toFinError,
        });
        const copy = yield* Effect.tryPromise({ try: async () => (await devOf(dirname(from))) !== (await devOf(dirname(dest.path))), catch: toFinError });
        yield* Effect.tryPromise({
          try: () => commitJobOutput(from, c.path, extra.sizeCap, copy, { noReplace: !p.overwrite || winNoReplace, publicMode: true, confineRoot: c.root, confineRootId: c.rootId }, cancel),
          catch: (e) => {
            const err = toFinError(e);
            if (winNoReplace && err.code === "SHM_REFUSED" && (err.details as { reason?: unknown } | undefined)?.reason === "exists") return REPLACE_UNSUPPORTED(dest.file);
            return commitError(err, jobDir, dest.file, confined);
          },
        }).pipe(Effect.onInterrupt(() => Effect.sync(() => cancel.cancel())));
        yield* Effect.promise(() => postRenderOnce(deps, ctx.job, c.path, answer.report, c));
        return answer;
      });
    },
  };
}

/**
 * A rerun whose project did not open (#863): the job fails and 5C removes `out/` with its
 * directory, so the error says the export was not committed. Another code than
 * `PROJECT_NOT_FOUND` (a busy volume, a held lease) keeps its code, details and fix.
 */
function notCommitted(projectId: string, e?: FinError): FinError {
  if (e !== undefined && e.code !== "PROJECT_NOT_FOUND") return finErrorRaw(e.code, `${e.message}; the export was not committed`, e.details, e.fix);
  const reason = (e?.details as { reason?: unknown } | undefined)?.reason;
  return finError("PROJECT_NOT_FOUND", `project ${projectId} could not be opened, so the export was not committed`, { projectId, ...(typeof reason === "string" ? { reason } : {}) }, "open the project at its folder, then render again");
}

/** Fires `PostRender` unless the job's record says it fired (Decision 19): the flag first, then the hook. */
async function postRenderOnce(
  deps: RenderKindDeps,
  job: Parameters<RenderHooks["postRender"]>[0],
  path: string,
  report: ExportReport,
  pin?: { readonly root: string; readonly rootId: string },
): Promise<void> {
  const p = job.params as RenderParams;
  const mine = (await readExportRecord(deps.serverData)).find((e) => e.job === job.id);
  if (mine?.postRender === true) return;
  const root = mine?.root ?? pin?.root;
  const rootId = mine?.rootId ?? pin?.rootId;
  await recordExport(deps.serverData, {
    job: job.id,
    path,
    ...(root === undefined ? {} : { root }),
    ...(rootId === undefined ? {} : { rootId }),
    host: mine?.host ?? hostname(),
    pid: mine?.pid ?? process.pid,
    postRender: true,
  });
  deps.hooks?.postRender(job, {
    jobId: job.id,
    projectId: p.projectId,
    timeline: p.timeline,
    template: report.template.name,
    purpose: p.purpose,
    destination: report.file,
    bytes: report.bytes,
    frames: report.frames,
    durationS: durationS(report.duration),
    warnings: report.warnings.map((w) => w.code),
  });
}

/**
 * What `register` hands `mediaRenderKind`, or `undefined` without `projects.onBranch` (#230 plan
 * Task 8). Its return type is inferred, not `RenderKindDeps`: `media-kinds-pin.test.ts` checks
 * that every `RenderKindDeps` field `MediaKindDeps` also names is forwarded, and pins the values.
 */
export function renderKindDeps(deps: MediaKindDeps) {
  const { onBranch, ensure } = deps.projects;
  if (onBranch === undefined) return undefined;
  const { renderHooks, exportsSwept } = deps;
  const report = deps.proxy === undefined ? {} : { report: deps.proxy.report };
  const checking = deps.proxy?.checking === undefined ? {} : { checking: deps.proxy.checking };
  const { svgChecks, templateChecks, templateJobs } = deps;
  const checks = { ...(svgChecks === undefined ? {} : { svgChecks }), ...(templateChecks === undefined ? {} : { templateChecks }), ...(templateJobs === undefined ? {} : { templateJobs }) };
  const render = { ...report, ...checking, ...checks, ...(renderHooks === undefined ? {} : { hooks: renderHooks }), ...(exportsSwept === undefined ? {} : { swept: exportsSwept }), ...(deps.mediaProbes === undefined ? {} : { mediaProbes: deps.mediaProbes }) };
  return { serverData: deps.serverData, ...(deps.jobsRoot === undefined ? {} : { jobsRoot: deps.jobsRoot }), ...render, projects: { onBranch, dirOf: deps.projects.dirOf, ...(ensure === undefined ? {} : { ensure }) } } satisfies RenderKindDeps;
}

/** Registers the kind given `projects.onBranch` (6E Task 13) (#230 plan Task 8; the order is `media.register.ts`'s). */
export const register: MediaKindRegister = (registry, deps) => {
  const k = renderKindDeps(deps);
  if (k !== undefined) registry.registerKind(mediaRenderKind(k));
};

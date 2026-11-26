// The worker probe of a file over the in-process sample limit (readiness audit MEDIAIO-2 part 2,
// agreed fix of 2026-11-17): the in-process probe expands at most 1,048,576 samples a track
// (`fin_probe::IN_PROCESS_MAX_SAMPLES`); a file over it answers `MEDIA_LIMIT {inProcessLimit:
// true, fingerprint}` before any table is expanded, and its caller hands it here: `asset.probe`
// and `asset.reprobe` through `probe.ts`, and the proxy, PCM, frame-feed and matte planning
// through [`workerBackedProbe`] (review B1). A `media.probe` job (`jobs/kinds/media.probe.ts`)
// probes it cold, granted that one file, and its `Probe` is the answer, its fingerprint the
// in-process one's (`FILE_CHANGED` otherwise). A file over the worker's own limit (16 Mi samples)
// is `MEDIA_LIMIT`. Without a job engine the in-process refusal stands.
// - **One job per file** (review S1): the job's identity is the fingerprint and a digest of the
//   file it binds (`source`), so concurrent probes of one file share it, and a probe asked again
//   after a `WAIT_TIMEOUT` joins it while it runs; at most two run at once (the `probe` pool).
// - **One deadline** (review S2): the caller's when it has one (`asset.probe`'s covers its
//   in-process phase too); a deadline already spent submits nothing.
// - **In its project** (review S3): the job names the caller's project, so only principals that
//   reach the project see it.
// The same worker checks a render's export over the in-process limit (#778, `exportCheck`): the
// commit's `checkExportOutput` refuses it before any table is expanded, and a `media.exportCheck`
// job (`jobs/kinds/media.exportCheck.ts`) checks it cold at the worker's 16 Mi limit (#224), within
// the commit's deadline (`WAIT_TIMEOUT` when it runs out, the job cancelled).
import { createHash } from "node:crypto";
import type { FinError, JobOwner, JobView, Probe } from "@finisher/contracts";
import type { ExportCheckParams, ExportReport, MediaProbeParams } from "@finisher/core-types";
import { BUDGETS } from "@finisher/contracts/budgets";
import { probe as nativeProbe } from "@finisher/fin-node";
import { Effect } from "effect";
import { finError, finErrorRaw, toFinError } from "../errors.ts";
import type { JobEngine } from "../jobs/api.ts";
import { MEDIA_EXPORT_CHECK } from "../jobs/kinds/media.exportCheck.ts";
import { MEDIA_PROBE, type MediaProbeHost } from "../jobs/kinds/media.probe.ts";
import type { CataloguedFile } from "../library/reach.ts";
import { exec } from "../library/states.ts";
import { type Deadline, deadlineIn, waitLeft } from "./deadline.ts";
import { ORIGINAL_FS } from "./original-fs.ts";
import { crashOf } from "./verdict-store.ts";

/** How long a probe waits for its job when its caller has no deadline (`asset.probe` is held for it: `fin`'s `held`). */
export const MEDIA_PROBE_WAIT_MS = BUDGETS.serverWaitMs.svgCheck;

/** How the in-process probe opened the file: its catalogue row, or a path (plain or beneath a root). */
export type ProbedVia = { readonly via: "library"; readonly row: CataloguedFile } | { readonly via: "path" };

export interface ProbeJobOptions {
  /** The caller's deadline; absent: [`MEDIA_PROBE_WAIT_MS`] from now. */
  readonly deadline?: Deadline;
  /** The project the probe is for (the job's `project`). */
  readonly projectId?: string;
}

export interface MediaProbeWorker {
  /**
   * The worker's probe of the file at `path` (canonical), opened `via` as the in-process probe
   * opened it, whose in-process refusal is `refused` (`MEDIA_LIMIT {inProcessLimit}`).
   */
  probe(via: ProbedVia, path: string, refused: FinError, opts?: ProbeJobOptions): Effect.Effect<Probe, FinError>;
  /**
   * The worker's check (`media.exportCheck`, #778) of the export at `path` (canonical) against
   * `report`, whose in-process check refused it with `refused` (`MEDIA_LIMIT {inProcessLimit}`):
   * succeeds when they agree; else the check's `PLAN_MISMATCH`, `WAIT_TIMEOUT` when the deadline
   * runs out (the job cancelled), or `refused` itself without a job engine.
   */
  exportCheck?(path: string, report: ExportReport, refused: FinError, opts?: ProbeJobOptions): Effect.Effect<void, FinError>;
}

export interface MediaProbeWorkerDeps {
  /** The job engine once it runs; absent: the in-process refusal stands. */
  readonly engine: () => (Pick<JobEngine, "submit" | "wait"> & Partial<Pick<JobEngine, "cancel">>) | undefined;
  /** The jobs' owner (the server's own work for an authorised probe). */
  readonly owner?: JobOwner;
  readonly waitMs?: number;
}

/** Whether `e` is the in-process sample limit's refusal a worker probe may lift. */
export function inProcessLimit(e: FinError): e is FinError & { details: { fingerprint: string } } {
  const d = e.details as { inProcessLimit?: unknown; fingerprint?: unknown } | null | undefined;
  return e.code === "MEDIA_LIMIT" && d?.inProcessLimit === true && typeof d.fingerprint === "string";
}

/** The digest of which file a job binds (`MediaProbeParams.source`): never the path itself. */
export function probeSource(via: ProbedVia, path: string): string {
  const id = via.via === "library" ? ["library", via.row.library, JSON.stringify(via.row.rel)] : ["path", path];
  return createHash("sha256").update(id.join("\0")).digest("hex");
}

/** `e` naming `path` as the caller gave it (the worker names the file it opened). */
function at(e: FinError, path: string): FinError {
  const d = e.details as Record<string, unknown> | null | undefined;
  return d !== null && typeof d === "object" && "path" in d ? finErrorRaw(e.code, e.message, { ...d, path }, e.fix) : e;
}

/** The fix of a file whose probe needs more memory than the worker has. */
const MEMORY_FIX = "this file's sample tables are too large to read here: re-wrap it (fewer, larger samples, or a non-fragmented MP4) and add it again";

/**
 * A worker job's failure as its caller's. Its memory limit ended the worker (the host's, or an
 * allocation past its address space): the file is too large to read here, not a crash to retry
 * (review of 53ea6edd1, item 2), `memory`'s error; else the job's own.
 */
function failureOf(job: JobView, path: string, memory: (cause: string) => FinError): FinError {
  const e = job.error;
  if (e === undefined) return finError("JOB_FAILED", `the ${job.kind} job ended ${job.state}`, { job: job.id, state: job.state, path });
  if (e.code === "WORKER_OOM" || (e.code === "WORKER_CRASHED" && crashOf(e.details) === "memory")) return memory(e.code);
  return at(finErrorRaw(e.code, e.message, e.details, e.fix), path);
}

/** What `media.exportCheck` holds the export against: the report's facts the check reads, no free text. */
export function exportExpect(r: ExportReport): ExportCheckParams["expect"] {
  return { bytes: r.bytes, videoCodec: r.video.codec, size: r.size, frames: r.frames, duration: r.duration, audioCodec: r.audio.codec, rate: r.audio.rate, channels: r.audio.channels, samples: r.verify.samples };
}

/** `e` naming the export it checked as `file` (the commit's `commitError` names it relative to the job), never `path`. */
function namedFile(e: FinError, path: string): FinError {
  const d = e.details as Record<string, unknown> | null | undefined;
  if (d === null || typeof d !== "object" || d.path !== path) return e;
  const { path: _p, ...rest } = d;
  return finErrorRaw(e.code, e.message, { ...rest, file: path }, e.fix);
}

function resultOf(job: JobView, path: string, fingerprint: string): Effect.Effect<Probe, FinError> {
  if (job.state !== "succeeded") {
    return Effect.fail(
      failureOf(job, path, (cause) =>
        finError("MEDIA_LIMIT", "the file's sample tables need more memory than a media probe is given", { limit: "memory", reason: "memory", path, job: job.id, cause }, MEMORY_FIX),
      ),
    );
  }
  const probed = job.result as Probe | null;
  // The worker answers a media probe of the content asked for; anything else is no answer (review O1).
  if (probed === null || typeof probed !== "object" || probed.kind !== "media") {
    return Effect.fail(finError("JOB_FAILED", "the media probe answered no media probe", { job: job.id, path }));
  }
  if (probed.fingerprint !== fingerprint) {
    return Effect.fail(finError("FILE_CHANGED", "the file changed while it was probed", { path, expected: fingerprint, actual: probed.fingerprint }, "probe the file again"));
  }
  return Effect.succeed(probed);
}

export function mediaProbeWorker(deps: MediaProbeWorkerDeps): MediaProbeWorker {
  const owner: JobOwner = deps.owner ?? { kind: "system", id: "media" };
  return {
    probe: (via, path, refused, opts = {}) =>
      Effect.gen(function* () {
        const engine = deps.engine();
        if (engine === undefined || !inProcessLimit(refused)) return yield* Effect.fail(refused);
        const deadline = opts.deadline ?? deadlineIn(deps.waitMs ?? MEDIA_PROBE_WAIT_MS);
        const timedOut = (details: Record<string, unknown>) =>
          finError("WAIT_TIMEOUT", "the media probe did not end in time", { path, ...details }, "probe the file again: a probe of the same file joins the one still running");
        // A deadline its in-process phase spent submits nothing (review S2).
        if (deadline.leftMs() <= 0) return yield* Effect.fail(timedOut({}));
        const fingerprint = refused.details.fingerprint;
        const source = probeSource(via, path);
        const params: MediaProbeParams =
          via.via === "library"
            ? {
                fingerprint,
                source,
                hash: true,
                file: { library: via.row.library, input: `library:${via.row.library}`, root: via.row.root, rel: via.row.rel, expect: via.row.expect, hydrate: via.row.hydrate },
              }
            : { fingerprint, source, hash: true };
        const host: MediaProbeHost | undefined = via.via === "path" ? { path } : undefined;
        // A job joined by `dedupe` keeps its first caller's project (and its owner's view of it).
        const job = yield* engine.submit(owner, {
          kind: MEDIA_PROBE,
          params,
          maxAttempts: 1,
          ...(opts.projectId === undefined ? {} : { project: opts.projectId }),
          ...(host === undefined ? {} : { host }),
        });
        const [done] = yield* engine
          .wait([job.id], { timeoutMs: waitLeft(deadline) })
          .pipe(Effect.mapError((e) => (e.code === "WAIT_TIMEOUT" ? timedOut({ ...(e.details as object), job: job.id }) : e)));
        return yield* resultOf(done as JobView, path, fingerprint);
      }),
    exportCheck: (path, report, refused, opts = {}) =>
      Effect.gen(function* () {
        const engine = deps.engine();
        if (engine === undefined || !inProcessLimit(refused)) return yield* Effect.fail(refused);
        const deadline = opts.deadline ?? deadlineIn(deps.waitMs ?? MEDIA_PROBE_WAIT_MS);
        const timedOut = (details: Record<string, unknown>) =>
          finError("WAIT_TIMEOUT", "the export's check by a media worker did not end in time", { path, ...details }, "run the export again (nothing was committed)");
        if (deadline.leftMs() <= 0) return yield* Effect.fail(timedOut({}));
        const params: ExportCheckParams = { fingerprint: refused.details.fingerprint, expect: exportExpect(report) };
        const job = yield* engine.submit(owner, {
          kind: MEDIA_EXPORT_CHECK,
          params,
          maxAttempts: 1,
          host: { path } satisfies MediaProbeHost,
          ...(opts.projectId === undefined ? {} : { project: opts.projectId }),
        });
        // The job is cancelled when its wait ends early: the deadline, or the hook interrupted.
        const cancel = engine.cancel === undefined ? Effect.void : Effect.ignore(engine.cancel(job.id));
        const [done] = yield* engine.wait([job.id], { timeoutMs: waitLeft(deadline) }).pipe(
          Effect.catch((e) => (e.code !== "WAIT_TIMEOUT" ? Effect.fail(e) : Effect.flatMap(cancel, () => Effect.fail(timedOut({ job: job.id }))))),
          Effect.onInterrupt(() => cancel),
        );
        const view = done as JobView;
        if (view.state === "succeeded") return;
        return yield* Effect.fail(
          failureOf(view, path, (cause) =>
            finError("MEDIA_LIMIT", "the export's sample tables need more memory than its check is given", { limit: "memory", reason: "memory", path, job: view.id, cause }, "export a shorter range"),
          ),
        );
      }).pipe(Effect.mapError((e) => (e === refused ? e : namedFile(e, path)))),
  };
}

/** The worker probes [`workerBackedProbe`] keeps, least recently used dropped first. */
export const WORKER_PROBES_KEPT = 256;

/**
 * fin-node's in-process `probe(path)` (`Probe` JSON) with a file over the in-process sample limit
 * probed by `worker` for `projectId` (review B1): the proxy, PCM, frame-feed and matte planning
 * read a probe of files `asset.probe` accepted through the worker. A worker's answer is kept by
 * the in-process fingerprint and the file (`probeSource`), at most [`WORKER_PROBES_KEPT`]: a
 * request asked again (a frame feed's, per request) reads it instead of starting a worker, and a
 * changed file, whose fingerprint the in-process probe reads each time, is probed again. `deadline`
 * bounds the worker's wait (a hook's budget). The in-process probe runs under the shared limiter
 * for originals (#218, `original-fs.ts`), a test's `base` too.
 */
export function workerBackedProbe(
  worker: MediaProbeWorker,
  base: (path: string) => Promise<string> = nativeProbe,
): (path: string, projectId?: string, deadline?: Deadline) => Promise<string> {
  const kept = new Map<string, string>();
  return async (path, projectId, deadline) => {
    try {
      return await ORIGINAL_FS.call(path, () => base(path), { kind: "probe" });
    } catch (e) {
      const refused = toFinError(e);
      if (!inProcessLimit(refused)) throw refused;
      const key = `${refused.details.fingerprint}\0${probeSource({ via: "path" }, path)}`;
      const hit = kept.get(key);
      if (hit !== undefined) {
        kept.delete(key);
        kept.set(key, hit);
        return hit;
      }
      const opts = { ...(projectId === undefined ? {} : { projectId }), ...(deadline === undefined ? {} : { deadline }) };
      const answer = JSON.stringify(await exec(worker.probe({ via: "path" }, path, refused, opts)));
      kept.set(key, answer);
      if (kept.size > WORKER_PROBES_KEPT) kept.delete(kept.keys().next().value!);
      return answer;
    }
  };
}

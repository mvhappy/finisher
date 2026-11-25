// The worker probe of `asset.probe` and `asset.reprobe` (readiness audit MEDIAIO-2 part 2, agreed
// fix of 2026-11-17): the in-process probe expands at most 1,048,576 samples a track
// (`fin_probe::IN_PROCESS_MAX_SAMPLES`); a file over it answers `MEDIA_LIMIT {inProcessLimit:
// true, fingerprint}` before any table is expanded, and `probe.ts` hands it here. A `media.probe`
// job (`jobs/kinds/media.probe.ts`) probes it cold, granted that one file, and its `Probe` is the
// answer, its fingerprint the in-process one's (`FILE_CHANGED` otherwise). A file over the
// worker's own limit (16 Mi samples) is `MEDIA_LIMIT`. Without a job engine the in-process
// refusal stands. The wait is the SVG check's (`asset.probe` is held for it: `fin`'s `held`).
import type { FinError, JobOwner, JobView, Probe } from "@finisher/contracts";
import type { MediaProbeParams } from "@finisher/core-types";
import { BUDGETS } from "@finisher/contracts/budgets";
import { Effect } from "effect";
import { finError, finErrorRaw } from "../errors.ts";
import type { JobEngine } from "../jobs/api.ts";
import { MEDIA_PROBE, type MediaProbeHost } from "../jobs/kinds/media.probe.ts";
import type { CataloguedFile } from "../library/reach.ts";
import { type Deadline, deadlineIn, waitLeft } from "./deadline.ts";

/** How long a probe waits for its job (one deadline with the caller's, when it has one). */
export const MEDIA_PROBE_WAIT_MS = BUDGETS.serverWaitMs.svgCheck;

/** How the in-process probe opened the file: its catalogue row, or a path (plain or beneath a root). */
export type ProbedVia = { readonly via: "library"; readonly row: CataloguedFile } | { readonly via: "path" };

export interface MediaProbeWorker {
  /**
   * The worker's probe of the file at `path` (canonical), opened `via` as the in-process probe
   * opened it, whose in-process refusal is `refused` (`MEDIA_LIMIT {inProcessLimit}`).
   */
  probe(via: ProbedVia, path: string, refused: FinError, deadline?: Deadline): Effect.Effect<Probe, FinError>;
}

export interface MediaProbeWorkerDeps {
  /** The job engine once it runs; absent: the in-process refusal stands. */
  readonly engine: () => Pick<JobEngine, "submit" | "wait"> | undefined;
  /** The jobs' owner (the server's own work for an authorised probe). */
  readonly owner?: JobOwner;
  readonly waitMs?: number;
}

/** Whether `e` is the in-process sample limit's refusal a worker probe may lift. */
export function inProcessLimit(e: FinError): e is FinError & { details: { fingerprint: string } } {
  const d = e.details as { inProcessLimit?: unknown; fingerprint?: unknown } | null | undefined;
  return e.code === "MEDIA_LIMIT" && d?.inProcessLimit === true && typeof d.fingerprint === "string";
}

/** `e` naming `path` as the caller gave it (the worker names the file it opened). */
function at(e: FinError, path: string): FinError {
  const d = e.details as Record<string, unknown> | null | undefined;
  return d !== null && typeof d === "object" && "path" in d ? finErrorRaw(e.code, e.message, { ...d, path }, e.fix) : e;
}

function resultOf(job: JobView, path: string): Effect.Effect<Probe, FinError> {
  if (job.state === "succeeded") return Effect.succeed(job.result as Probe);
  const e = job.error;
  if (e === undefined) return Effect.fail(finError("JOB_FAILED", `the media probe ended ${job.state}`, { job: job.id, state: job.state, path }));
  return Effect.fail(at(finErrorRaw(e.code, e.message, e.details, e.fix), path));
}

export function mediaProbeWorker(deps: MediaProbeWorkerDeps): MediaProbeWorker {
  const owner: JobOwner = deps.owner ?? { kind: "system", id: "media" };
  return {
    probe: (via, path, refused, deadline) =>
      Effect.gen(function* () {
        const engine = deps.engine();
        if (engine === undefined || !inProcessLimit(refused)) return yield* Effect.fail(refused);
        const fingerprint = refused.details.fingerprint;
        const params: MediaProbeParams =
          via.via === "library"
            ? {
                fingerprint,
                hash: true,
                file: { library: via.row.library, input: `library:${via.row.library}`, root: via.row.root, rel: via.row.rel, expect: via.row.expect, hydrate: via.row.hydrate },
              }
            : { fingerprint, hash: true };
        const host: MediaProbeHost | undefined = via.via === "path" ? { path } : undefined;
        const job = yield* engine.submit(owner, { kind: MEDIA_PROBE, params, maxAttempts: 1, ...(host === undefined ? {} : { host }) });
        const left = waitLeft(deadline ?? deadlineIn(deps.waitMs ?? MEDIA_PROBE_WAIT_MS));
        const [done] = yield* engine.wait([job.id], { timeoutMs: left }).pipe(
          Effect.mapError((e) => (e.code === "WAIT_TIMEOUT" ? finError(e.code, e.message, { ...(e.details as object), job: job.id, path }, "probe the file again: its worker probe keeps running") : e)),
        );
        const probed = yield* resultOf(done as JobView, path);
        // The worker refuses another fingerprint; the answer is checked again here.
        if (probed.fingerprint !== fingerprint) {
          return yield* Effect.fail(finError("FILE_CHANGED", "the file changed while it was probed", { path, expected: fingerprint, actual: probed.fingerprint }, "probe the file again"));
        }
        return probed;
      }),
  };
}

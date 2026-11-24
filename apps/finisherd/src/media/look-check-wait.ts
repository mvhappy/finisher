// How the checks wait for a check job's end (`template-check.ts`, `svg-check.ts`): a direct
// caller (`asset.probe`, the commit gate, `media.svgVerdict`) within its deadline; a look's check,
// run whole from the looks' queue (`look-check-queue.ts`, #253, #568), until the job has ended,
// its staged input (and font files) held all along, past any wait: a queued job has no bound of
// its own, and an input let go while it waits is a later `JOB_INPUT_INVALID`.
import type { FinError, JobView } from "@finisher/contracts";
import { Effect } from "effect";
import type { JobEngine } from "../jobs/api.ts";

/** What the checks need of the job engine: submitting and waiting, and its host's caps when it has them. */
export type CheckEngine = Pick<JobEngine, "submit" | "wait"> & Partial<Pick<JobEngine, "workers">>;

/** A look's shortest wait between asking again for its job's end, so a zero wait (tests) never spins. */
export const WAIT_FLOOR_MS = 50;

/** A look-started check's wait (one per `ensure` run). */
export interface LookWait {
  /** Each wait after the first. */
  readonly sliceMs: number;
}

/** One run's hold: what lets its input go (once). */
export interface LookRun {
  readonly look: LookWait;
  readonly release: () => void;
}

/** A job's end. */
export type LookEnd = { readonly job: JobView };

/** `f`, run at most once. */
export function once(f: () => void): () => void {
  let done = false;
  return () => {
    if (done) return;
    done = true;
    f();
  };
}

/** The end of job `id` in waits of `timeoutMs`, then `sliceMs`; after each run-out wait `next` may end it. */
const endOf = (engine: CheckEngine, id: string, timeoutMs: number, sliceMs: number, next: () => Effect.Effect<LookEnd | undefined, FinError>): Effect.Effect<LookEnd, FinError> =>
  engine.wait([id], { timeoutMs }).pipe(
    Effect.map(([done]): LookEnd => ({ job: done as JobView })),
    Effect.catch((e: FinError) =>
      e.code !== "WAIT_TIMEOUT"
        ? Effect.fail(e)
        : Effect.flatMap(next(), (end) => (end !== undefined ? Effect.succeed(end) : endOf(engine, id, Math.max(sliceMs, WAIT_FLOOR_MS), sliceMs, next))),
    ),
  );

/** The end of job `id` (just submitted): within `timeoutMs`, or, for a look's run, however long it takes. */
export function waitEnd(engine: CheckEngine, id: string, timeoutMs: number, run?: LookRun): Effect.Effect<LookEnd, FinError> {
  if (run === undefined) return engine.wait([id], { timeoutMs }).pipe(Effect.map(([done]): LookEnd => ({ job: done as JobView })));
  return endOf(engine, id, timeoutMs, run.look.sliceMs, () => Effect.succeed(undefined));
}

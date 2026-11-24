// How the checks wait for a check job's end (`template-check.ts`, `svg-check.ts`): a direct
// caller (`asset.probe`, the commit gate, `media.svgVerdict`) within its deadline; a look's check,
// run whole from the looks' queue (`look-check-queue.ts`, #253, #568), until the job has ended,
// its staged input (and font files) held all along, past any wait: a queued job has no bound of
// its own, and an input let go while it waits is a later `JOB_INPUT_INVALID`.
//
// The backstop (#569): a look's job the engine never dispatches would hold the looks' queue for
// ever. Measured from the look's own submit, each wait that runs out once the looks' back-off has
// passed (so the back-off plus up to one wait slice) asks the engine for the job (`get`):
// - `queued`, no `pause {all}` holding dispatch, and no direct waiter holding it (`makeWaiters`,
//   counted per dedupe identity from before their submit, so one joining meanwhile is seen):
//   failed (`failQueued`, in the same synchronous turn as the read; it leaves a job that has
//   started alone, and then the look waits on), and the look ends (`stalled: cancelled`; the
//   caller backs the fingerprint off and lets its input go);
// - `paused`, or `queued` under a `pause {all}` (a user's pause, never overridden): the look stops
//   waiting (`stalled: paused`; backed off, its queue slot freed), but its input stays held by a
//   detached waiter until the job ends, at most `LOOK_DETACHED_HOLDS` per server (the queue's,
//   which remembers their jobs); past that, such a job no direct waiter holds is failed instead;
// - `running`: left alone (the kind's `timeoutS` bounds it).
// A look never submits while a `pause {all}` holds dispatch (it stops at once, `stalled: paused`:
// no job is left queued for no one, to fail `JOB_INPUT_INVALID` after the resume), and one whose
// submit joins a job already held that way, or paused, or queued under a `pause {all}` (one that
// landed meanwhile), stops at once too, its own input let go: each back-off cycle of a paused
// fingerprint never waits or holds again. An engine without `get` and `failQueued`
// (tests' fakes) has no backstop.
import type { FinError, JobView } from "@finisher/contracts";
import { Effect } from "effect";
import { finError } from "../errors.ts";
import type { JobEngine } from "../jobs/api.ts";
import type { LookCheckQueue } from "./look-check-queue.ts";

/** What the checks need of the job engine: submitting and waiting; its host's caps, and what the backstop asks, when it has them. */
export type CheckEngine = Pick<JobEngine, "submit" | "wait"> & Partial<Pick<JobEngine, "workers" | "get" | "failQueued" | "pausedAll">>;

/** The end a look's backstop gives a job no one else waits on. */
const STALLED = finError("JOB_CANCELLED", "a look's check stayed queued past the looks' back-off", { reason: "lookBackstop" });

/** A look's shortest wait between asking again for its job's end, so a zero wait (tests) never spins. */
export const WAIT_FLOOR_MS = 50;

/** A look-started check's wait (one per `ensure` run): made by the caller, which reads `detached` when it ends. */
export interface LookWait {
  readonly queue: Pick<LookCheckQueue, "detach" | "holds">;
  /** Each wait after the first. */
  readonly sliceMs: number;
  /** The looks' back-off: how long past its submit a job may stay queued before the backstop. */
  readonly backoffMs: number;
  /** Removes the look's stage, once a detached hold has ended. */
  readonly cleanup: () => Promise<unknown>;
  /** Set when the input went to a detached waiter (a paused job): the caller keeps the stage. */
  detached: boolean;
}

/** One run's hold: what lets its input go (once), and whether a direct waiter holds its job. */
export interface LookRun {
  readonly look: LookWait;
  readonly release: () => void;
  readonly direct: () => boolean;
}

/** A job's end, or a look that stopped waiting at the backstop. */
export type LookEnd = { readonly job: JobView } | { readonly stalled: "cancelled" | "paused" };

/** `f`, run at most once. */
export function once(f: () => void): () => void {
  let done = false;
  return () => {
    if (done) return;
    done = true;
    f();
  };
}

/** Direct (non-look) waiters per dedupe identity: `add` before the submit; its result, called when that waiter stops waiting. */
export function makeWaiters(): { readonly add: (key: string) => () => void; readonly has: (key: string) => boolean } {
  const by = new Map<string, number>();
  return {
    add: (key) => {
      by.set(key, (by.get(key) ?? 0) + 1);
      return once(() => {
        const left = (by.get(key) ?? 1) - 1;
        if (left > 0) by.set(key, left);
        else by.delete(key);
      });
    },
    has: (key) => (by.get(key) ?? 0) > 0,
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

/** Whether `job` is held by a user's pause: its own, or a `pause {all}` keeping it queued. */
const userPaused = (engine: CheckEngine, job: JobView): boolean => job.state === "paused" || (job.state === "queued" && engine.pausedAll === true);

/** The backstop (module docs), asked after a look's wait ran out; `undefined`: wait on. */
function backstop(engine: CheckEngine, id: string, since: number, run: LookRun): Effect.Effect<LookEnd | undefined, FinError> {
  const { get, failQueued } = engine;
  const { look } = run;
  if (get === undefined || failQueued === undefined || Date.now() - since < look.backoffMs) return Effect.succeed(undefined);
  // Read and fail in one turn; a job that started meanwhile is left alone and waited on.
  const failed = (): Effect.Effect<LookEnd | undefined, FinError> =>
    run.direct() ? Effect.succeed(undefined) : Effect.map(failQueued(id, STALLED), (v) => (v.state === "failed" ? ({ stalled: "cancelled" } as const) : undefined));
  return Effect.flatMap(get(id), (job): Effect.Effect<LookEnd | undefined, FinError> => {
    if (!userPaused(engine, job)) return job.state === "queued" ? failed() : Effect.succeed(undefined);
    // A user's pause: the input stays held until the job ends, by a detached waiter (bounded).
    look.detached = true;
    const held = look.queue.detach(id, () =>
      Effect.runPromise(endOf(engine, id, look.sliceMs, look.sliceMs, () => Effect.succeed(undefined)))
        .catch(() => undefined)
        .finally(() => {
          run.release();
          void look.cleanup();
        }),
    );
    if (held) return Effect.succeed({ stalled: "paused" } as const);
    look.detached = false;
    return failed();
  });
}

/**
 * The end of `job` (just submitted): within `timeoutMs`, or, for a look's run, until it ends or
 * the backstop stops it; at once when the submit joined a job a user's pause holds (module docs).
 */
export function waitEnd(engine: CheckEngine, job: JobView, timeoutMs: number, run?: LookRun): Effect.Effect<LookEnd, FinError> {
  const id = job.id;
  if (run === undefined) return engine.wait([id], { timeoutMs }).pipe(Effect.map(([done]): LookEnd => ({ job: done as JobView })));
  if (run.look.queue.holds(id) || userPaused(engine, job)) return Effect.succeed({ stalled: "paused" });
  const since = Date.now();
  return endOf(engine, id, timeoutMs, run.look.sliceMs, () => backstop(engine, id, since, run));
}

/** `submit`, then `waitEnd`; a look submits nothing while a `pause {all}` holds dispatch (module docs). */
export function submitAndWait(engine: CheckEngine, submit: () => Effect.Effect<JobView, FinError>, timeoutMs: number, run?: LookRun): Effect.Effect<LookEnd, FinError> {
  if (run !== undefined && engine.pausedAll === true) return Effect.succeed({ stalled: "paused" });
  return Effect.flatMap(submit(), (job) => waitEnd(engine, job, timeoutMs, run));
}

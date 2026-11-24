// How the checks wait for a check job's end (`template-check.ts`, `svg-check.ts`): a direct
// caller (`asset.probe`, the commit gate, `media.svgVerdict`) within its deadline; a look's check,
// run whole from the looks' queue (`look-check-queue.ts`, #253, #568), until the job has ended,
// its staged input (and font files) held all along, past any wait: a queued job has no bound of
// its own, and an input let go while it waits is a later `JOB_INPUT_INVALID`.
//
// The backstop (#569): a look's job the engine never dispatches would hold the looks' queue for
// ever. Measured from the look's own submit, once the looks' back-off has passed, each run-out
// wait asks the engine for the job (`get`):
// - `queued`, and no direct waiter holds it (`makeWaiters`, counted per dedupe identity from
//   before their submit, so one joining meanwhile is seen): cancelled, and the look ends
//   (`stalled: cancelled`; the caller backs the fingerprint off and lets its input go);
// - `paused` (a user's pause, never overridden by a cancel): the look stops waiting
//   (`stalled: paused`; backed off, its queue slot freed), but its input stays held by a detached
//   waiter until the job ends, at most `LOOK_DETACHED_HOLDS` of them per server (the queue's);
//   past that, a paused job no direct waiter holds is cancelled instead;
// - `running`: left alone (the kind's `timeoutS` bounds it).
// An engine without `get` and `cancel` (tests' fakes) has no backstop.
import type { FinError, JobView } from "@finisher/contracts";
import { Effect } from "effect";
import type { JobEngine } from "../jobs/api.ts";
import type { LookCheckQueue } from "./look-check-queue.ts";

/** What the checks need of the job engine: submitting and waiting; its host's caps, and `get` and `cancel` for the backstop, when it has them. */
export type CheckEngine = Pick<JobEngine, "submit" | "wait"> & Partial<Pick<JobEngine, "workers" | "get" | "cancel">>;

/** A look's shortest wait between asking again for its job's end, so a zero wait (tests) never spins. */
export const WAIT_FLOOR_MS = 50;

/** A look-started check's wait (one per `ensure` run): made by the caller, which reads `detached` when it ends. */
export interface LookWait {
  readonly queue: Pick<LookCheckQueue, "detach">;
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

/** The backstop (module docs), asked after a look's wait ran out; `undefined`: wait on. */
function backstop(engine: CheckEngine, id: string, since: number, run: LookRun): Effect.Effect<LookEnd | undefined, FinError> {
  const { get, cancel } = engine;
  const { look } = run;
  if (get === undefined || cancel === undefined || Date.now() - since < look.backoffMs) return Effect.succeed(undefined);
  const cancelled: Effect.Effect<LookEnd | undefined, FinError> = Effect.suspend(() =>
    run.direct() ? Effect.succeed(undefined) : Effect.as(cancel(id), { stalled: "cancelled" } as const),
  );
  return Effect.flatMap(get(id), (job): Effect.Effect<LookEnd | undefined, FinError> => {
    if (job.state === "queued") return cancelled;
    if (job.state !== "paused") return Effect.succeed(undefined);
    // A user's pause: the input stays held until the job ends, by a detached waiter (bounded).
    look.detached = true;
    const held = look.queue.detach(() =>
      Effect.runPromise(endOf(engine, id, look.sliceMs, look.sliceMs, () => Effect.succeed(undefined)))
        .catch(() => undefined)
        .finally(() => {
          run.release();
          void look.cleanup();
        }),
    );
    if (held) return Effect.succeed({ stalled: "paused" } as const);
    look.detached = false;
    return cancelled;
  });
}

/** The end of job `id` (just submitted): within `timeoutMs`, or, for a look's run, until it ends or the backstop stops it. */
export function waitEnd(engine: CheckEngine, id: string, timeoutMs: number, run?: LookRun): Effect.Effect<LookEnd, FinError> {
  if (run === undefined) return engine.wait([id], { timeoutMs }).pipe(Effect.map(([done]): LookEnd => ({ job: done as JobView })));
  const since = Date.now();
  return endOf(engine, id, timeoutMs, run.look.sliceMs, () => backstop(engine, id, since, run));
}

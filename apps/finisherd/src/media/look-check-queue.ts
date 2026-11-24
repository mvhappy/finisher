// The looks' background checks, one at a time per server (#253, #568): a look meeting N unchecked
// templates or SVGs (`template-check.ts` and `svg-check.ts` `ensure`) ran N checks at once, each
// with its own job and stage copy, and a check that outlived its wait had its stage removed while
// its job stayed queued (a later `JOB_INPUT_INVALID`, and a back-off for nothing). Each
// look-started check now runs whole (read, stage, submit, wait for the job's end:
// `look-check-wait.ts`) through one FIFO of width 1, one instance per server shared by both kinds
// (`wiring.ts`). Only looks use it: `asset.probe`, the commit gate and `media.svgVerdict` call their
// check directly and never wait behind looks. It also bounds the detached holds of looks whose
// job a user paused (#569): their input stays held until the job ends, outside the FIFO.

/** Looks' checks waiting or running at most: past it, a look starts nothing (a later look asks again). */
export const LOOK_CHECKS_QUEUED = 64;
/** Detached holds of paused jobs' inputs at most (#569): past it, such a job is cancelled instead. */
export const LOOK_DETACHED_HOLDS = 64;

export interface LookCheckQueue {
  /**
   * Runs `task` once every task offered before it has ended (one at a time, in order); the
   * promise is the task's. `undefined` when `max` tasks are already waiting or running: nothing
   * runs. A task's failure is its own: the next one runs all the same.
   */
  offer<A>(task: () => Promise<A>): Promise<A> | undefined;
  /** Runs `hold` of job `job` now, outside the FIFO, counted until it settles; `false` (nothing runs) past `detachedMax`. */
  detach(job: string, hold: () => Promise<unknown>): boolean;
  /** Whether a detached hold of job `job` is running (a look joining that job stops at once). */
  holds(job: string): boolean;
  /** Tasks waiting or running. */
  readonly size: number;
  /** Detached holds running. */
  readonly detached: number;
}

export function makeLookCheckQueue(max: number = LOOK_CHECKS_QUEUED, detachedMax: number = LOOK_DETACHED_HOLDS): LookCheckQueue {
  let tail: Promise<unknown> = Promise.resolve();
  let size = 0;
  /** Detached holds running, per job. */
  const held = new Map<string, number>();
  let detached = 0;
  return {
    offer: <A>(task: () => Promise<A>): Promise<A> | undefined => {
      if (size >= max) return undefined;
      size += 1;
      const p = tail.then(() => task()).finally(() => {
        size -= 1;
      });
      tail = p.catch(() => undefined);
      return p;
    },
    detach: (job, hold) => {
      if (detached >= detachedMax) return false;
      detached += 1;
      held.set(job, (held.get(job) ?? 0) + 1);
      void Promise.resolve()
        .then(hold)
        .catch(() => undefined)
        .finally(() => {
          detached -= 1;
          const left = (held.get(job) ?? 1) - 1;
          if (left > 0) held.set(job, left);
          else held.delete(job);
        });
      return true;
    },
    holds: (job) => held.has(job),
    get size() {
      return size;
    },
    get detached() {
      return detached;
    },
  };
}

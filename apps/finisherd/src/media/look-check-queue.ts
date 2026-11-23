// The looks' background checks, one at a time per server (#253): a look meeting N unchecked
// templates (`template-check.ts` `ensure`) ran N checks at once, each with its own job and stage
// copy, and a check that outlived its wait had its stage removed while its job stayed queued (a
// later `JOB_INPUT_INVALID`, and a back-off for nothing). Each look-started check now runs whole
// (read, stage, submit, wait) through one FIFO of width 1, so its wait starts when it runs. Only
// looks use it: `asset.probe` and the commit gate call their check directly and never wait
// behind looks. Generic, so the SVG checks can adopt it.

/** Looks' checks waiting or running at most: past it, a look starts nothing (a later look asks again). */
export const LOOK_CHECKS_QUEUED = 64;

export interface LookCheckQueue {
  /**
   * Runs `task` once every task offered before it has ended (one at a time, in order); the
   * promise is the task's. `undefined` when `max` tasks are already waiting or running: nothing
   * runs. A task's failure is its own: the next one runs all the same.
   */
  offer<A>(task: () => Promise<A>): Promise<A> | undefined;
  /** Tasks waiting or running. */
  readonly size: number;
}

export function makeLookCheckQueue(max: number = LOOK_CHECKS_QUEUED): LookCheckQueue {
  let tail: Promise<unknown> = Promise.resolve();
  let size = 0;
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
    get size() {
      return size;
    },
  };
}

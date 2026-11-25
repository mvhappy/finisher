// A controlled `ProbeClock` (`path-probe.ts`): time moves only when a test advances it, so the
// probes' 100 ms wait never passes by itself, under any load.
import { afterEach, beforeEach } from "vitest";
import { type ProbeClock, useProbeClock } from "../../src/agent/path-probe.ts";

/** Lets every pending promise reaction run (a macrotask turn). */
export const flush = (): Promise<void> => new Promise((r) => setImmediate(r));

/**
 * A clock at `start` ms; `advance(ms)` moves it and fires the timers then due, in order. With
 * `early`, the first timer set wakes that many ms before it is due (as Node's may).
 */
export function manualProbeClock(start = 0, early = 0) {
  let t = start;
  let wakeEarly = early;
  const timers: { at: number; fire: () => void }[] = [];
  const clock: ProbeClock = {
    now: () => t,
    after: (ms, fire) => {
      const timer = { at: t + ms - wakeEarly, fire };
      wakeEarly = 0;
      timers.push(timer);
      return () => {
        const i = timers.indexOf(timer);
        if (i >= 0) timers.splice(i, 1);
      };
    },
  };
  const advance = async (ms: number) => {
    const end = t + ms;
    for (;;) {
      timers.sort((a, b) => a.at - b.at);
      const next = timers[0];
      if (next === undefined || next.at > end) break;
      timers.shift();
      t = next.at;
      next.fire();
      await flush();
    }
    t = end;
    await flush();
  };
  return { clock, advance };
}

/**
 * Holds the probes' clock still (`manualProbeClock`) in every test of the file or `describe`
 * that calls it, restored after each (#741, as #589 did for agent-harness-ask): a request
 * probe's 100 ms wait never passes under load, so a decision never falls back to the
 * fail-closed card by chance. `wall()` gives a test that means to exercise a probe's timeout
 * (a mount that never answers) the wall clock back for the rest of that test.
 */
export function holdProbeClock(): { readonly wall: () => void } {
  let restore: (() => void) | undefined;
  const wall = () => {
    restore?.();
    restore = undefined;
  };
  beforeEach(() => {
    restore = useProbeClock(manualProbeClock().clock);
  });
  afterEach(wall);
  return { wall };
}

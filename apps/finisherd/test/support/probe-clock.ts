// A controlled `ProbeClock` (`path-probe.ts`): time moves only when a test advances it, so the
// probes' 100 ms wait never passes by itself, under any load.
import type { ProbeClock } from "../../src/agent/path-probe.ts";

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

// One deadline for a held RPC (owner decision D4; Batch Q review of CLI-3). A call that waits on
// something else first (the capability answer, a first check) and then on its own job ends
// within its budget-table wait as a whole, never the sum of both: `fin` reads the call with
// that wait plus slack (`crates/fin/src/budget.rs`, `held`), so a slow first phase cannot turn
// into a false `SERVER_TIMEOUT`. Each phase gets what is left.
import { Effect } from "effect";

export interface Deadline {
  /** Milliseconds left, never below 0. */
  readonly leftMs: () => number;
}

export function deadlineIn(ms: number, now: () => number = Date.now): Deadline {
  const end = now() + ms;
  return { leftMs: () => Math.max(0, end - now()) };
}

/** `effect`, cut when `d` runs out: then `orElse`'s answer. */
export function within<A, E, A2, E2>(effect: Effect.Effect<A, E>, d: Deadline, orElse: () => Effect.Effect<A2, E2>): Effect.Effect<A | A2, E | E2> {
  return effect.pipe(Effect.timeoutOrElse({ duration: d.leftMs(), orElse }));
}

/** A job wait's `timeoutMs` under `d`: what is left (at least 1 ms, so a spent deadline still asks once). */
export const waitLeft = (d: Deadline): number => Math.max(1, d.leftMs());

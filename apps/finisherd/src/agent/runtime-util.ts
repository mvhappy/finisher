// Small helpers of `Runtime` that read nothing of it, split out of `runtime.ts` (7G Task 1, to
// keep it under the size limit). Moves only.

import type { FinError, Principal } from "@finisher/contracts";
import { Cause, Effect, Exit, Option } from "effect";
import { toFinError } from "../errors.ts";

/** What an `allow` on a `budget` approval adds (Decision 21). */
export interface BudgetRaise {
  readonly tokens?: number;
  readonly moneyMicros?: number;
  readonly wallMs?: number;
}

/** A promise-returning body as an Effect failing with its `FinError`. */
export const attempt = <A>(f: () => Promise<A>): Effect.Effect<A, FinError> => Effect.tryPromise({ try: f, catch: toFinError });

export const principalRef = (p: Principal) => `${p.kind}:${p.id}`;

/** Runs `e`, rejecting with its `FinError` (not a fiber failure). */
export async function exitOf<A>(e: Effect.Effect<A, FinError>): Promise<A> {
  const exit = await Effect.runPromiseExit(e);
  if (Exit.isSuccess(exit)) return exit.value;
  const err = Cause.findErrorOption(exit.cause);
  throw Option.isSome(err) ? err.value : Cause.squash(exit.cause);
}

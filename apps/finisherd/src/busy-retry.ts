// `ENGINE_BUSY` for the server's own engine reads (readiness audit NODE-3 review; owner decision
// D4: a short call answers `ENGINE_BUSY` at once and the caller retries). The op stream's page
// and gap reads, the media first-use snapshots and the review lineage reads retry through this
// one policy; `fin` retries its read-only calls the same way (`crates/fin/src/busy_retry.rs`).
import type { FinError } from "@finisher/contracts";
import { Effect } from "effect";

/**
 * The waits before each retry: three retries, ×2.5 apart, each jittered to 50–150 % of its
 * value. `ENGINE_BUSY` means a long call (verify, rebuild, compact, takeover, recover) has the
 * store; those run for seconds or more, so a reader cannot outwait one. The retries cover the
 * short windows: a call that lands as a long call is about to give the store back, or one of a
 * takeover's brief swaps. At most 1.5 × 485 ms ≈ 0.73 s of waiting in all, so a stream or a
 * first-use run stalls well within a second before the `ENGINE_BUSY` is its answer; the jitter
 * keeps readers that met the same long call from retrying in step.
 */
export const BUSY_RETRY_DELAYS_MS: ReadonlyArray<number> = [50, 125, 310];

export const isBusy = (e: unknown): boolean => (e as { code?: unknown } | null | undefined)?.code === "ENGINE_BUSY";

/** `read`, tried again after each `ENGINE_BUSY` per `BUSY_RETRY_DELAYS_MS`; any other error is its own. */
export function retryBusy<A>(read: Effect.Effect<A, FinError>, random: () => number = Math.random): Effect.Effect<A, FinError> {
  const attempt = (i: number): Effect.Effect<A, FinError> =>
    Effect.catchIf(
      read,
      (e) => isBusy(e) && i < BUSY_RETRY_DELAYS_MS.length,
      () => Effect.andThen(Effect.sleep(`${Math.round(BUSY_RETRY_DELAYS_MS[i]! * (0.5 + random()))} millis`), attempt(i + 1)),
    );
  return attempt(0);
}

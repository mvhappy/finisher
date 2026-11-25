// Small pieces of the library service (plan 5D Task 10): running its Effects, timers, and the
// offline reasons of root states (Decisions 17, 18).
import type { RootState, VolumeIdentity } from "@finisher/core-types";
import { FinError, type JobOwner } from "@finisher/contracts";
import { Effect, Exit } from "effect";

/** The owner of every job the library service and the stage pump submit. */
export const SYSTEM_OWNER: JobOwner = { kind: "system", id: "library" };

export interface ServiceTimers {
  after(ms: number, f: () => void): () => void;
}

export const realTimers: ServiceTimers = {
  after(ms, f) {
    const t = setTimeout(f, ms);
    t.unref?.();
    return () => clearTimeout(t);
  },
};

/** Runs `e`, rejecting with its `FinError`. */
export async function exec<A>(e: Effect.Effect<A, FinError>): Promise<A> {
  const exit = await Effect.runPromiseExit(e);
  if (Exit.isSuccess(exit)) return exit.value;
  const fail = exit.cause.reasons.find((r) => r._tag === "Fail");
  if (fail !== undefined && fail._tag === "Fail") throw fail.error;
  throw new FinError({ code: "INTERNAL", message: "a library operation failed", details: { cause: String(exit.cause) } });
}

export const toFin = (e: unknown): FinError => (e instanceof FinError ? e : new FinError({ code: "INTERNAL", message: String(e), details: {} }));

/** The offline reason of a root state (codes for `offlineReason` and `library.status`). */
export function offlineReason(state: RootState | undefined): string {
  switch (state?.state) {
    case "unmounted":
      return "ROOT_UNMOUNTED";
    case "volumeChanged":
      return "ROOT_VOLUME_CHANGED";
    case "empty":
      return "ROOT_EMPTY_SUSPECT";
    case "timeout":
      return "ROOT_TIMEOUT";
    case "unreachable":
      return "ROOT_UNREACHABLE";
    default:
      return "LIBRARY_OFFLINE";
  }
}

export const identityOf = (s: Extract<RootState, { state: "online" }>): VolumeIdentity => {
  const { state: _s, ...identity } = s;
  return identity;
};

export const sameVolume = (a: VolumeIdentity, b: VolumeIdentity): boolean => JSON.stringify(a) === JSON.stringify(b);

/** Offline reasons shown as `library.status` warnings. */
export const WARNING_REASONS = new Set(["ROOT_EMPTY_SUSPECT", "ROOT_DROP_SUSPECT", "ROOT_UNMOUNTED", "ROOT_VOLUME_CHANGED", "RESOURCE_STUCK", "CATALOG_TOO_NEW"]);

/** Each library warning's words (the one warning shape, #571): the library's own, then a
 * directory's (`details.dir`). */
const WARNING_MESSAGES: Readonly<Record<string, string>> = {
  ROOT_EMPTY_SUSPECT: "The library's root is empty; it may not be mounted",
  ROOT_DROP_SUSPECT: "Most of the library's files vanished at once; they are not marked missing until the root is confirmed",
  ROOT_UNMOUNTED: "The library's root is not mounted",
  ROOT_VOLUME_CHANGED: "The library's root is on another volume than before",
  RESOURCE_STUCK: "The library's scan is stuck on a resource",
  CATALOG_TOO_NEW: "The library's catalog was written by a newer Finisher",
  WATCH_DEGRADED: "Watching the library for changes is degraded; scans still find them",
  NAME_COLLISION: "Some names in the library differ only by case or Unicode form",
};
const DIR_WARNING_MESSAGES: Readonly<Record<string, string>> = {
  ROOT_UNMOUNTED: "A directory of the library is not mounted",
  DIR_EMPTY_SUSPECT: "A directory of the library is empty; it may not be mounted",
};

/** The library warning `code` with its words and `details`. */
export function libraryWarning(code: string, details?: { dir?: string; count?: number }): { code: string; message: string; details?: { dir?: string; count?: number } } {
  const words = (details?.dir === undefined ? WARNING_MESSAGES : DIR_WARNING_MESSAGES)[code] ?? WARNING_MESSAGES[code] ?? code;
  return details === undefined ? { code, message: words } : { code, message: words, details };
}

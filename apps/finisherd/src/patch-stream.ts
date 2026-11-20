// `patches.subscribe` (arch D50, control-plane §9; #320): the op stream's order, generation
// check and endings (`op-stream.ts`), carrying entity-level patches instead of op records.
// Every patch is read from the log through the engine (`patchesPageAt`, fin-store's
// `patches_page_at`: the state before the page, each record replayed, `patch::between` of
// consecutive states); a live commit only says how far to read. Subscribers of one branch
// share a page read in flight, so N clients cost one engine read per commit, not N.
import type { FinError, Generation } from "@finisher/contracts";
import type { PatchRecord } from "@finisher/core-types";
import type { Engine } from "@finisher/fin-node";
import { Stream } from "effect";
import { BATCH_CHARS, PAGE_RECORDS, type StreamSource } from "./op-stream.ts";

type Subscribe = <T extends { readonly rev: number }>(
  projectId: string,
  branch: string,
  fromRev: number,
  generation: Generation | undefined,
  source: StreamSource<T>,
) => Stream.Stream<T, FinError>;

/** Page reads in flight, per engine, by branch and start: one read answers every subscriber that asks for it. */
const inFlight = new WeakMap<Engine, Map<string, Promise<string>>>();

function sharedPage(engine: Engine, branch: string, after: number): Promise<string> {
  let reads = inFlight.get(engine);
  if (reads === undefined) inFlight.set(engine, (reads = new Map()));
  const key = `${branch}\u0000${after}`;
  const pending = reads.get(key);
  if (pending !== undefined) return pending;
  const read = engine.patchesPageAt(branch, after, PAGE_RECORDS, BATCH_CHARS).finally(() => reads.delete(key));
  reads.set(key, read);
  return read;
}

export const PATCH_SOURCE: StreamSource<PatchRecord> = { page: sharedPage, key: "patches", live: false };

/** A start the store can no longer rebuild (`REV_UNAVAILABLE {reason: folded}`): read the project again. */
function refetch(e: FinError): FinError {
  if (e.code !== "REV_UNAVAILABLE") return e;
  return { ...e, fix: "read the project again (snapshot.get) and subscribe from its rev" };
}

export function patchStream(subscribe: Subscribe, projectId: string, branch: string, fromRev: number, generation: Generation | undefined): Stream.Stream<PatchRecord, FinError> {
  return subscribe(projectId, branch, fromRev, generation, PATCH_SOURCE).pipe(Stream.mapError(refetch));
}

// `patches.subscribe` (arch D50, control-plane §9; #320): the op stream's order, generation
// check and endings (`op-stream.ts`), carrying entity-level patches instead of op records.
// Every patch is read from the log through the engine (`patchesPageAt`, fin-store's
// `patches_page_at`: the state before the page, each record replayed, `patch::between` of
// consecutive states); a live commit only says how far to read.
import type { FinError, Generation } from "@finisher/contracts";
import type { PatchRecord } from "@finisher/core-types";
import { Stream } from "effect";
import { BATCH_CHARS, PAGE_RECORDS, type StreamSource } from "./op-stream.ts";

type Subscribe = <T extends { readonly rev: number }>(
  projectId: string,
  branch: string,
  fromRev: number,
  generation: Generation | undefined,
  source: StreamSource<T>,
) => Stream.Stream<T, FinError>;

/**
 * Each subscriber reads its own pages: a read shared by cursor alone could answer a subscriber
 * that started after it (missing a rev) or at another generation (review of #320).
 */
export const PATCH_SOURCE: StreamSource<PatchRecord> = {
  page: (engine, branch, after) => engine.patchesPageAt(branch, after, PAGE_RECORDS, BATCH_CHARS),
  key: "patches",
  live: false,
};

/** A start the store can no longer rebuild (`REV_UNAVAILABLE {reason: folded}`): read the project again. */
function refetch(e: FinError): FinError {
  if (e.code !== "REV_UNAVAILABLE") return e;
  return { ...e, fix: "read the project again (snapshot.get) and subscribe from its rev" };
}

export function patchStream(subscribe: Subscribe, projectId: string, branch: string, fromRev: number, generation: Generation | undefined): Stream.Stream<PatchRecord, FinError> {
  return subscribe(projectId, branch, fromRev, generation, PATCH_SOURCE).pipe(Stream.mapError(refetch));
}

// `patches.subscribe` (arch D50, control-plane §9; #320): the op stream's order, generation
// check and endings (`op-stream.ts`), carrying entity-level patches instead of op records.
// Every patch is read from the log through the engine (`patchesPageAt`, fin-store's
// `patches_page_at`: the state before the page, each record replayed, `patch::between` of
// consecutive states); a live commit only says how far to read, and a read reaches no further
// than the rev it needs (#346). Subscribers in step share a read in flight (`sharedPage`).
import type { FinError, Generation } from "@finisher/contracts";
import type { PatchRecord } from "@finisher/core-types";
import type { Engine } from "@finisher/fin-node";
import { Stream } from "effect";
import { BATCH_CHARS, type Known, PAGE_RECORDS, type StreamSource } from "./op-stream.ts";

type Subscribe = <T extends { readonly rev: number }>(
  projectId: string,
  branch: string,
  fromRev: number,
  generation: Generation | undefined,
  source: StreamSource<T>,
) => Stream.Stream<T, FinError>;

type Want = { readonly generation?: Known | undefined; readonly to?: number | undefined };
type Pending = { readonly read: Promise<string>; readonly seen: Promise<{ generation: Generation; count: number }> };

/** Page reads in flight, per engine (a reopened project has another), by branch, start and limit. */
const inFlight = new WeakMap<Engine, Map<string, Pending>>();

function begin(engine: Engine, reads: Map<string, Pending>, key: string, branch: string, after: number, limit: number): Pending {
  const read = engine.patchesPageAt(branch, after, limit, BATCH_CHARS);
  const seen = read.then((json) => {
    const r = JSON.parse(json) as { generation: Generation; patches: unknown[] };
    return { generation: r.generation, count: r.patches.length };
  });
  const pending = { read, seen };
  reads.set(key, pending);
  read
    .finally(() => {
      if (reads.get(key) === pending) reads.delete(key);
    })
    .catch(() => undefined);
  seen.catch(() => undefined);
  return pending;
}

/** The page answers this subscriber as a read of its own would: patches, at exactly the generation it accounts for. */
const answers = (want: Want | undefined, seen: { generation: Generation; count: number }) =>
  seen.count > 0 && want?.generation?.n !== undefined && want.generation.incarnation === seen.generation.incarnation && want.generation.n === seen.generation.n;

/**
 * A page of patches after `after`, at most up to `want.to` (#346). A read already in flight for the
 * same page is joined (never by a first read, which is always its own), but it started before
 * this call: its answer is used only when it holds
 * patches at exactly the generation the subscriber accounts for (a prefix of what a read of its
 * own would bring); otherwise (empty, another generation, failed) the subscriber reads again,
 * joining a read started after its call or starting one. A shared read thus never answers a
 * subscriber with less than its own would, nor at another generation.
 */
export async function sharedPage(engine: Engine, branch: string, after: number, want?: Want): Promise<string> {
  const limit = want?.to === undefined ? PAGE_RECORDS : Math.min(PAGE_RECORDS, Math.max(1, want.to - after));
  const key = `${branch}\u0000${after}\u0000${limit}`;
  let reads = inFlight.get(engine);
  if (reads === undefined) inFlight.set(engine, (reads = new Map()));
  const joined = reads.get(key);
  // A subscriber's first read (no target yet) is its own: a read started before its call could
  // hold a history rewound since at the very generation its token names, whose marker it will
  // never see (review of #346). Later subscribers may join it.
  if (joined === undefined || want?.to === undefined) return begin(engine, reads, key, branch, after, limit).read;
  const usable = await joined.seen.then(
    (seen) => answers(want, seen),
    () => false,
  );
  if (usable) return joined.read;
  const later = reads.get(key);
  return later !== undefined && later !== joined ? later.read : begin(engine, reads, key, branch, after, limit).read;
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

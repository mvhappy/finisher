// `review.request`'s last step (arch D42, #354; spec §8.1): after the change list is planned,
// one synchronous step reads the pair's items and writes, so nothing interleaves between them
// (`node:sqlite` calls, no yield). The open item of the pair and author answers `existing:
// true` (an overlapping request made it); else a session asking for its own root adopts the
// pair's open author-less item it asked for (one made before reviews 0003) at the snapshot
// planned for its author, unless an operation that read the item's scope is still in flight
// (`ReviewWorkflow.busy`: the item is answered unchanged, a later request adopts it); else a new
// item opens. A failed plan adopts nothing.
import type { ReviewItem, Snapshot } from "@finisher/contracts";
import type { ReviewPlan } from "@finisher/core-types";
import { type Caller, principalKey, type ReviewRequest, type ReviewWorkflow } from "./workflow.ts";

/** A review's source and target (ids) in a project. */
export interface Pair {
  readonly projectId: string;
  readonly source: string;
  readonly target: string;
}

/** The pair's open author-less item `c` asked for: what a session's request of its own root adopts. */
export function adoptable(w: ReviewWorkflow, c: Caller, pair: Pair): ReviewItem | undefined {
  const old = w.store.findOpen(pair.projectId, "branchReview", pair.source, pair.target);
  return old !== undefined && old.requestedBy.principal === principalKey(c.principal) ? old : undefined;
}

/** Opens, answers or adopts the item `plan` (made for `author`) is for; synchronous (see above). */
export function settle(w: ReviewWorkflow, c: Caller, req: ReviewRequest, pair: Pair, author: string | undefined, plan: ReviewPlan, snapshot: Snapshot): { item: ReviewItem; existing: boolean } {
  const found = w.store.findOpen(pair.projectId, "branchReview", pair.source, pair.target, author);
  if (found !== undefined) return { item: found, existing: true };
  const by = principalKey(c.principal);
  const old = author === undefined ? undefined : adoptable(w, c, pair);
  if (old !== undefined && author !== undefined) {
    if (w.busy(old.id)) return { item: old, existing: true };
    const adopted = w.store.adopt(old.id, author, by, snapshot);
    if (adopted !== undefined) {
      if (adopted.id === old.id) {
        w.planner.forget(old.id);
        w.planner.remember(adopted, snapshot, plan);
      }
      return { item: adopted, existing: true };
    }
  }
  const item = w.store.open({
    ...pair,
    kind: "branchReview",
    snapshot,
    title: req.title,
    ...(req.summary === undefined ? {} : { summary: req.summary }),
    requestedBy: { principal: by, actor: c.meta.actor },
    ...(author === undefined ? {} : { author }),
  });
  w.planner.remember(item, snapshot, plan);
  return { item, existing: false };
}

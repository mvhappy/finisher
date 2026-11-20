// Archiving an agent's branch once nothing of it is left to merge (arch D42; spec §8.2): the
// conditions a review merge's archive (`merge.ts`) and a last writer's end (#352) share, and the
// end's own archive.
//
// - **At a merge** (`merge.ts` `archiveIfFinished`): the item's source and target.
// - **At the last writer's end** (`archiveAtLastEnd`, the review link's `sessionEnded` for every
//   end reason, `deleted` too): the ended session's root, into the target of its newest `merged`
//   `branchReview` item (by `closedAt`, then id), when none of its `branchReview` items is open
//   (any target, any author) and no writer session of it is live. A root no review merged is left
//   alone. It completes the archive a merge deferred for a live co-writer (#307).
// - It is written by the system: author `system:finisherd`, txId `<sessionId>.end.archive` (one
//   end per session: `ended` is final), journalled as a `system` actor with that session, under a
//   guard that allows the root alone and denies every protected branch (a protected root is
//   refused: not archived). No restore step: a co-writer joins only through a live writer of the
//   root, so none can join once the last one ended.
import type { FinError, ReviewItem } from "@finisher/contracts";
import { REVIEW_OPEN_STATES } from "@finisher/contracts";
import type { ReviewPlan, WriteGuard } from "@finisher/core-types";
import { Effect } from "effect";
import type { CallMeta } from "../diagnostics.ts";
import { SYSTEM } from "./conflicts.ts";
import type { ReviewWorkflow } from "./workflow.ts";

/** The prefixes of a credential's author (`authorOf`): an agent's branch is archived once merged. */
export const CREDENTIAL_AUTHOR = /^(agent|mcp):/;

/** Entry statuses that a merge of the source into the target would still copy (`left_to_merge`). */
export const LEFT: ReadonlySet<string> = new Set(["willMerge", "dependsOnSkipped", "conflict"]);

/** Whether a fresh plan shows nothing left to merge: complete, and no entry `LEFT`, on the source or an ancestor. */
export const nothingLeft = (plan: ReviewPlan): boolean => !plan.truncated && !plan.entries.some((e) => LEFT.has(e.status));

/** The newest `merged` item of `items`: by `closedAt`, a tie by id. */
function newestMerged(items: ReadonlyArray<ReviewItem>): ReviewItem | undefined {
  const newer = (a: ReviewItem, b: ReviewItem) => (b.closedAt ?? 0) > (a.closedAt ?? 0) || ((b.closedAt ?? 0) === (a.closedAt ?? 0) && b.id > a.id);
  return items.filter((i) => i.state === "merged").reduce<ReviewItem | undefined>((a, i) => (a === undefined || newer(a, i) ? i : a), undefined);
}

/**
 * At the end of session `sessionId`, whose root is `branch` (an id): archives the root when the
 * rules above hold; whether this call archived it. A root already archived is not written (and
 * nothing is observed for it); a duplicate archive by two ends at once answers `false`. A refused
 * write (a protected root) fails, for the caller to report.
 */
export function archiveAtLastEnd(w: ReviewWorkflow, projectId: string, branch: string, sessionId: string): Effect.Effect<boolean, FinError> {
  return Effect.gen(function* () {
    const items = w.store.list(projectId, { kind: "branchReview" }).filter((i) => i.source === branch);
    if (items.some((i) => REVIEW_OPEN_STATES.includes(i.state))) return false;
    const target = newestMerged(items)?.target;
    if (target === undefined) return false;
    const archivedNow = Effect.map(w.engine.branches(projectId), (bs) => bs.find((b) => b.id === branch)?.state === "archived");
    const root = (yield* w.engine.branches(projectId)).find((b) => b.id === branch);
    if (root === undefined || root.state === "archived" || !CREDENTIAL_AUTHOR.test(root.createdBy)) return false;
    if (!nothingLeft(yield* w.planner.now(projectId, branch, target))) return false;
    // Read after the end was applied: the ending session is not counted.
    if (w.liveWriters(projectId, branch).length > 0) return false;
    const deny = w.store.policy(projectId).protected;
    const guard: WriteGuard = { allowBranches: [branch], ...(deny.length === 0 ? {} : { denyBranches: [...deny] }) };
    const meta: CallMeta = { actor: { kind: "system", session: sessionId }, guard };
    const payload = { projectId, txId: `${sessionId}.end.archive`, author: SYSTEM, branch, archived: true };
    const wrote = yield* Effect.matchEffect(w.engine.write(projectId, "branchSet", payload, meta), {
      onSuccess: () => Effect.succeed(true),
      // Another end (or a person) archived it meanwhile: fin-store has nothing to change.
      onFailure: (e) => Effect.flatMap(archivedNow, (done) => (done && e.code === "INVALID_OP" ? Effect.succeed(false) : Effect.fail(e))),
    });
    if (!wrote) return false;
    yield* w.observeArchived(projectId, branch, SYSTEM);
    return true;
  });
}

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
//   refused: not archived). It is checked again after the write and undone when the root changed
//   meanwhile. No restore step for a joiner: a co-writer joins only through a live writer of the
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

/** The root's review items, whether one is open, and the newest merged one's target. */
function reviewsOf(w: ReviewWorkflow, projectId: string, branch: string): { readonly open: boolean; readonly target: string | undefined } {
  const items = w.store.list(projectId, { kind: "branchReview" }).filter((i) => i.source === branch);
  return { open: items.some((i) => REVIEW_OPEN_STATES.includes(i.state)), target: newestMerged(items)?.target };
}

/**
 * At the end of session `sessionId`, whose root is `branch` (an id): archives the root when the
 * rules above hold; whether this call archived it. A root already archived is not written (and
 * nothing is observed for it); a duplicate archive by two ends at once answers `false`. A refused
 * write (a protected root) fails, for the caller to report.
 *
 * fin-store's `branchSet` takes no expected head, so the reads above race the write: afterwards
 * the root must be archived by this write (a replay of the key after a restore answers the stored
 * record, and is `false`), at the head the plan saw, with nothing left in a fresh plan, no review
 * item open and the same newest merged target. Once archived the root takes no commit and no
 * review request, so these reads are final. Else the archive is undone (`<sessionId>.end.unarchive`)
 * and the answer is `false`; a restore that fails leaves it archived, observed, and fails.
 */
export function archiveAtLastEnd(w: ReviewWorkflow, projectId: string, branch: string, sessionId: string): Effect.Effect<boolean, FinError> {
  return Effect.gen(function* () {
    const before = reviewsOf(w, projectId, branch);
    if (before.open || before.target === undefined) return false;
    const target = before.target;
    const rootNow = Effect.map(w.engine.branches(projectId), (bs) => bs.find((b) => b.id === branch));
    const root = yield* rootNow;
    if (root === undefined || root.state === "archived" || !CREDENTIAL_AUTHOR.test(root.createdBy)) return false;
    const plan = yield* w.planner.now(projectId, branch, target);
    if (!nothingLeft(plan)) return false;
    // Read after the end was applied: the ending session is not counted.
    if (w.liveWriters(projectId, branch).length > 0) return false;
    const deny = w.store.policy(projectId).protected;
    const guard: WriteGuard = { allowBranches: [branch], ...(deny.length === 0 ? {} : { denyBranches: [...deny] }) };
    const meta: CallMeta = { actor: { kind: "system", session: sessionId }, guard };
    const set = (archived: boolean) =>
      w.engine.write(projectId, "branchSet", { projectId, txId: `${sessionId}.end.${archived ? "archive" : "unarchive"}`, author: SYSTEM, branch, archived }, meta);
    const wrote = yield* Effect.matchEffect(set(true), {
      onSuccess: () => Effect.succeed(true),
      // Another end (or a person) archived it meanwhile: fin-store has nothing to change.
      onFailure: (e) => Effect.flatMap(rootNow, (now) => (now?.state === "archived" && e.code === "INVALID_OP" ? Effect.succeed(false) : Effect.fail(e))),
    });
    if (!wrote) return false;
    const after = yield* rootNow;
    if (after?.state !== "archived") return false;
    const stillDone = Effect.gen(function* () {
      if (after.head !== plan.source.seq) return false;
      const fresh = yield* w.planner.now(projectId, branch, target);
      if (fresh.source.seq !== plan.source.seq || !nothingLeft(fresh)) return false;
      const now = reviewsOf(w, projectId, branch);
      return !now.open && now.target === target;
    });
    if (yield* stillDone) {
      yield* w.observeArchived(projectId, branch, SYSTEM);
      return true;
    }
    // Changed under the archive: undone; a restore that fails leaves it archived, for a person.
    return yield* Effect.matchEffect(set(false), {
      onSuccess: () => Effect.succeed(false),
      onFailure: (e) => Effect.andThen(w.observeArchived(projectId, branch, SYSTEM), Effect.fail(e)),
    });
  });
}

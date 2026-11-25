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
// - **The sweep** (`sweep.ts`, #367): the same rule for a root whose end check was skipped (a
//   failed open, a crash, a request in flight at the end), keyed by the newest merged item.
// - It is written by the system (`archiveWhenFinished`): author `system:finisherd`, txId
//   `<sessionId>.end.archive` at an end (one end per session: `ended` is final), journalled as a
//   `system` actor with that session, or `<itemId>.sweep.archive` for the sweep, as `system`
//   alone; under a guard that allows the root alone and denies every protected branch (a
//   protected root is refused: not archived), read with the write under the policy gate. No
//   restore step: a co-writer joins only through a live writer of the root, so none can join
//   once the last one ended.
// - **Races** (#352 round 2): the write carries `expectHead`, the root's head the plan saw, which
//   fin-store checks in the write's transaction (`CONFLICT {reason: headMoved}`: a commit landed
//   meanwhile, not archived); the root's items are read again and the source marked exclusive in
//   one synchronous step right before the write (`marks.ts`), so no request or re-derivation is
//   in flight across it, and one that starts during it waits and then finds the root archived.
//   Nothing is undone after the write. Residual (spec §8.2): an undo or revert on the target
//   between the plan and the write.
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
export function newestMerged(items: ReadonlyArray<ReviewItem>): ReviewItem | undefined {
  const newer = (a: ReviewItem, b: ReviewItem) => (b.closedAt ?? 0) > (a.closedAt ?? 0) || ((b.closedAt ?? 0) === (a.closedAt ?? 0) && b.id > a.id);
  return items.filter((i) => i.state === "merged").reduce<ReviewItem | undefined>((a, i) => (a === undefined || newer(a, i) ? i : a), undefined);
}

/** The root's review items: whether one is open, and the newest merged one. */
function reviewsOf(w: ReviewWorkflow, projectId: string, branch: string): { readonly open: boolean; readonly newest: ReviewItem | undefined } {
  const items = w.store.list(projectId, { kind: "branchReview" }).filter((i) => i.source === branch);
  return { open: items.some((i) => REVIEW_OPEN_STATES.includes(i.state)), newest: newestMerged(items) };
}

const reasonOf = (e: FinError): unknown => (e.details as { reason?: unknown } | null)?.reason;

/** What an archive of a finished root is written as: its txId, and the session of an end. */
export interface FinishedArchive {
  readonly txId: string;
  /** The ended session (journalled as `{system, session}`); absent for the sweep (`{system}`). */
  readonly session?: string | undefined;
  /**
   * The sweep's: the newest merged item it keyed the archive by. The root's newest merged item
   * must be that one, not marked `sourceArchived`, at the first read and in the last synchronous
   * step before the write (an end compares the newest merged item's target only).
   */
  readonly item?: string | undefined;
}

/**
 * At the end of session `sessionId`, whose root is `branch` (an id): `archiveWhenFinished` with
 * `<sessionId>.end.archive`.
 */
export function archiveAtLastEnd(w: ReviewWorkflow, projectId: string, branch: string, sessionId: string): Effect.Effect<boolean, FinError> {
  return archiveWhenFinished(w, projectId, branch, { txId: `${sessionId}.end.archive`, session: sessionId });
}

/**
 * Archives the root `branch` (an id) when the rules above hold; whether this call archived it.
 * A root already archived, one that moved since it was planned, and one a request or
 * re-derivation holds are not archived (`false`, nothing observed); so is a replay of the key
 * after a person restored the root (fin-store answers the stored record). A refused write (a
 * protected root) or a failed read fails, for the caller to report; nothing is undone. The
 * protected list is read and the write made under the project's policy gate held shared
 * (`underPolicy`, #367), taken after the plan and before the mark, so a policy write lands
 * before or after both. The newest merged item as the last synchronous step before the write read
 * it (the one planned against, or a newer review merged into the same target meanwhile) is
 * marked `sourceArchived` as soon as the write succeeds, inside that hold: a restore landing
 * before the read after it leaves it marked (#367).
 */
export function archiveWhenFinished(w: ReviewWorkflow, projectId: string, branch: string, how: FinishedArchive): Effect.Effect<boolean, FinError> {
  return Effect.gen(function* () {
    const before = reviewsOf(w, projectId, branch);
    const planned = before.newest;
    if (before.open || planned?.target === undefined) return false;
    const target = planned.target;
    const sameItem = () => how.item === undefined || (planned.id === how.item && !w.store.sourceArchived(how.item));
    if (!sameItem()) return false;
    const rootNow = Effect.map(w.engine.branches(projectId), (bs) => bs.find((b) => b.id === branch));
    const root = yield* rootNow;
    if (root === undefined || root.state === "archived" || !CREDENTIAL_AUTHOR.test(root.author)) return false;
    const plan = yield* w.planner.now(projectId, branch, target);
    if (!nothingLeft(plan) || root.head !== plan.sourceHead.seq) return false;
    // Read after the end was applied: the ending session is not counted.
    if (w.liveWriters(projectId, branch).length > 0) return false;
    // The newest merged item when the mark was taken (`ready`): the one the write archives after.
    let atWrite: ReviewItem = planned;
    const write = Effect.suspend(() => {
      const deny = w.store.policy(projectId).protected;
      const guard: WriteGuard = { allowBranches: [branch], ...(deny.length === 0 ? {} : { denyBranches: [...deny] }) };
      const meta: CallMeta = { actor: { kind: "system", ...(how.session === undefined ? {} : { session: how.session }) }, guard };
      const payload = { projectId, txId: how.txId, author: SYSTEM, branch, archived: true, expectHead: plan.sourceHead.seq };
      return Effect.matchEffect(w.engine.write(projectId, "branchSet", payload, meta), {
        onSuccess: () =>
          Effect.sync(() => {
            try {
              w.store.markSourceArchived(projectId, branch, atWrite.id);
            } catch (e) {
              w.warn(`cannot mark review ${atWrite.id} as archived: ${String(e)}`);
            }
            return true;
          }),
        onFailure: (e) =>
          // The root moved since the plan, or another end (or a person) archived it meanwhile.
          (e.code === "CONFLICT" && reasonOf(e) === "headMoved") || (e.code === "INVALID_OP" && (e.details as { archived?: unknown } | null)?.archived === true)
            ? Effect.succeed(false)
            : Effect.fail(e),
      });
    });
    // The last synchronous step before the write: no item opened since the first read, and no
    // request or re-derivation of the root in flight (the mark).
    const ready = () => {
      const now = reviewsOf(w, projectId, branch);
      if (now.open || now.newest === undefined) return false;
      const ok = how.item === undefined ? now.newest.target === target : now.newest.id === how.item && sameItem();
      if (ok) atWrite = now.newest;
      return ok;
    };
    const wrote = yield* w.underPolicy(projectId, Effect.suspend(() => w.marks.exclusive(projectId, branch, ready, write)));
    if (wrote !== true) return false;
    // For the answer only: a replay after a restore answers the stored record, the root active.
    if ((yield* rootNow)?.state !== "archived") return false;
    yield* w.observeArchived(projectId, branch, SYSTEM, true);
    return true;
  });
}

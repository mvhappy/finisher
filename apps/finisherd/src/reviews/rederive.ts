// Re-derived reviews (5E plan Decision 22, spec §8.1 and §3.1's damage rule): items live in this
// server's `control.db`, so a project opened on a server that never saw its branches (a move,
// a copy, a reset `control.db`) has agent branches with changes and no review. When a project is
// loaded, every active branch an `agent:` or `mcp:` credential made, that still has changes to
// merge into its fork parent and has no open `branchReview` into that parent and none a person dismissed or rejected, gets one marked
// `rederived: true`. Comments and accept marks of the old server's items are lost; rejections
// are not (they are `drop` records, so a dropped transaction is no longer a change to merge).
// Idempotent; at most `REDERIVE_MAX` per load, the rest on the next one. Never fails the load.
//
// Failures are per branch (#360): a branch's plan or open failing or throwing (a defect) is a
// warning (`w.warn`, with the branch id) and the next branch goes on; `REVIEW_LIMIT` from the
// open ends the loop (the next would fail too). Interruption is not caught. `made` lives outside
// the pass and the outer catch answers it, so a throw outside any branch (the loop header's read)
// still answers the ids already opened.
//
// Per author (arch D42, #307): the item made is author-less (the whole branch), and only author-
// less items of the pair count as seen; open or dismissed author items cover their scope, and an
// item is made only when some open record of the branch is outside every one of them. The pair's
// items are read again after a branch is planned and checked in the same synchronous step as the
// open (#356), so an item opened during the plan is never doubled or reported as made. Each
// branch's plan-and-open runs with the branch marked shared (`marks.ts`, #352) and reads its state
// again under the mark: a branch a last writer's end archived meanwhile gets no item.
import { REVIEW_OPEN_STATES, REVIEW_TITLE_MAX, type ReviewItem } from "@finisher/contracts";
import { Effect } from "effect";
import { toFinError } from "../errors.ts";
import { isOpenEntry, snapshotOf } from "./plan.ts";
import type { ReviewWorkflow } from "./workflow.ts";

/** Items one load may make. */
export const REDERIVE_MAX = 64;

/** Who the system's own writes are. */
const SYSTEM = "system:finisherd";

const CREDENTIAL_AUTHOR = /^(agent|mcp):/;

/** A branch and the parent it is reviewed into. */
type Pair = { readonly id: string; readonly parent?: string | null };

/** Re-derives the project's reviews; answers the ids of the items it opened. Never fails. */
export function rederive(w: ReviewWorkflow, projectId: string): Effect.Effect<ReadonlyArray<string>> {
  return Effect.suspend(() => {
    const made: string[] = [];
    let limited = false;
    const warn = (what: string, e: unknown) => {
      try {
        w.warn(`re-derivation ${what}: ${e instanceof Error ? e.message : String(e)}`);
      } catch {
        // a failing warning sink must not fail the load
      }
    };
    const task = Effect.gen(function* () {
      const branches = yield* w.engine.branches(projectId);
      // Skipped: a branch with an open review into its parent, or one a person dismissed or rejected.
      // A `merged` (or superseded) review does not count: changes left after a partial merge are reviewed again.
      // Read live for each branch: an item adopted (#354) while an earlier branch was planned may
      // no longer cover this one.
      const read = () => w.store.list(projectId, { kind: "branchReview" });
      const ofPair = (items: ReadonlyArray<ReviewItem>, b: Pair) => items.filter((i) => i.source === b.id && i.target === b.parent);
      const seen = (items: ReadonlyArray<ReviewItem>) =>
        items.some((i) => i.author === undefined && (REVIEW_OPEN_STATES.includes(i.state) || i.state === "dismissed" || i.state === "rejected"));
      for (const b of branches) {
        if (limited || made.length >= REDERIVE_MAX) break;
        if (b.state !== "active" || b.parent == null || !CREDENTIAL_AUTHOR.test(b.createdBy) || seen(ofPair(read(), b))) continue;
        yield* w.marks
          .shared(
            projectId,
            b.id,
            Effect.gen(function* () {
              if ((yield* w.engine.branches(projectId)).find((x) => x.id === b.id)?.state !== "active") return;
              const plan = yield* w.planner.now(projectId, b.id, b.parent!);
              // #356: the pair's items are read again after the plan, and `seen`, the coverage and the
              // open run in one synchronous step (`node:sqlite` and the scope are synchronous; no
              // yield between), so an item opened while the branch was planned is counted and never
              // answered as `made`. A throwing open is a typed failure.
              const opened = yield* Effect.try({
                try: () => {
                  const items = ofPair(read(), b);
                  if (seen(items)) return undefined;
                  const covering = items
                    .filter((i) => i.author !== undefined && (REVIEW_OPEN_STATES.includes(i.state) || i.state === "dismissed"))
                    .map((i) => w.planner.scope(i, plan));
                  if (!plan.entries.some((e) => e.branch === b.id && isOpenEntry(e) && !covering.some((s) => s.origins.has(e.origin)))) return undefined;
                  const snapshot = snapshotOf(plan, w.clock());
                  const item = w.store.open({
                    projectId,
                    kind: "branchReview",
                    source: b.id,
                    target: b.parent!,
                    snapshot,
                    title: [...`Review of ${b.name}`].slice(0, REVIEW_TITLE_MAX).join(""),
                    requestedBy: { principal: SYSTEM },
                    rederived: true,
                  });
                  return { item, snapshot };
                },
                catch: toFinError,
              });
              if (opened === undefined) return;
              // Answered as soon as it is opened; a failing `remember` only costs the cached plan.
              made.push(opened.item.id);
              yield* Effect.sync(() => w.planner.remember(opened.item, opened.snapshot, plan));
            }),
          )
          .pipe(
            Effect.catch((e) =>
              Effect.sync(() => {
                if (e.code === "REVIEW_LIMIT") limited = true;
                warn(`of ${b.id}`, e);
              }),
            ),
            Effect.catchDefect((d) => Effect.sync(() => warn(`of ${b.id} (defect)`, d))),
          );
      }
    });
    return task.pipe(
      Effect.catch((e) => Effect.sync(() => warn("stopped", e))),
      Effect.catchDefect((d) => Effect.sync(() => warn("stopped (defect)", d))),
      Effect.map(() => made as ReadonlyArray<string>),
    );
  });
}

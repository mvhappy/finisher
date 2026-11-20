// The archive sweep (#367; spec sub-project 5 §8.2): the last writer's end rule (`archive.ts`) for
// a root whose end check was skipped or failed: a joiner's failed open (it ends in the store
// directly), a crash between an end and its check, a request in flight at the end (it holds the
// root's mark, so the end does not archive, and then opens nothing), and every best-effort failure
// of the end's step (a failed plan, `headMoved`, a busy mark).
//
// - **Triggers:** at project load, after re-derivation (`sweepArchives`, the reviews service's
//   `opened`); after a `review.request` releases its mark (`Sweeps.afterRequest`, detached: it
//   never changes the request's answer or latency). A joiner's failed open runs the end's own step
//   (`SessionCredentials.ended` → `ReviewLink.sessionEnded`), not the sweep.
// - **Candidates,** by cheap reads only: a root not archived that an `agent:`/`mcp:` credential
//   made, with no open `branchReview` item, whose newest `merged` one is not marked
//   `sourceArchived`, and no live writer; roots this server already swept since that merge
//   without archiving them (refused, records left, a busy mark: in memory) last, else newest merge
//   first; at most `SWEEP_MAX` per load (each makes one plan), the rest on later loads (the set
//   is never evicted and does not rotate: 64 newer untried roots on every load starve a tried one).
//   Each root's newest merged item is read again right before its plan; `archiveWhenFinished`
//   then runs with txId `<that item's id>.sweep.archive` (item ids are ULIDs; fin-store binds the
//   key to its author and branch), actor `{system}`, held to that item: still the newest merged
//   one and unmarked in the write's last synchronous step. One key per merged item.
// - **Memory** (reviews 0004): every archive in effect this server makes or observes marks the
//   source's merged items (`observeArchived`; `branch.set`'s and the runtime's read the branch
//   first, so a replayed `branch.set` that leaves it active marks nothing), a review merged into
//   an archived source is marked at its merge, and an end's or sweep's archive marks the newest
//   merged item its last synchronous step read as soon as its write succeeds. So a root a person restored after a merge's, an end's, the
//   sweep's or their own archive is left alone: the rule alone cannot tell a missed check from a
//   restore on purpose.
// - **Writers bound:** the live writers answer none until the agent side binds them, so no sweep
//   runs before (`writersBound`). A session recovery left `interrupted` is live and keeps its root.
// - Never fails: a refusal (a protected root) or a failed read is one warning.
import type { FinError, ReviewItem } from "@finisher/contracts";
import { REVIEW_OPEN_STATES } from "@finisher/contracts";
import { Effect } from "effect";
import { archiveWhenFinished, CREDENTIAL_AUTHOR, newestMerged } from "./archive.ts";
import type { ReviewWorkflow } from "./workflow.ts";

/** Roots one load sweep plans. */
export const SWEEP_MAX = 64;

/** The sweep's txId for the newest merged item of a root. */
export const sweepKey = (itemId: string): string => `${itemId}.sweep.archive`;

/**
 * The cheap part of the rule, synchronous: writers bound, no open item of `source`, its newest
 * merged item not marked `sourceArchived`, no live writer; that item, else undefined.
 */
function unswept(w: ReviewWorkflow, projectId: string, items: ReadonlyArray<ReviewItem>, source: string): ReviewItem | undefined {
  if (!w.writersBound) return undefined;
  const mine = items.filter((i) => i.source === source);
  if (mine.some((i) => REVIEW_OPEN_STATES.includes(i.state))) return undefined;
  const newest = newestMerged(mine);
  if (newest === undefined || w.store.sourceArchived(newest.id)) return undefined;
  return w.liveWriters(projectId, source).length > 0 ? undefined : newest;
}

const branchReviews = (w: ReviewWorkflow, projectId: string) => w.store.list(projectId, { kind: "branchReview" });

/**
 * The sweep of one root (`branch`, an id); whether it archived it. Its newest merged item is read
 * right before the plan and keys the archive, which the core holds to that item (`item`); one
 * that does not archive it (a failure too) is recorded as tried (`Sweeps.tried`).
 */
export function sweepRoot(w: ReviewWorkflow, projectId: string, branch: string): Effect.Effect<boolean, FinError> {
  return Effect.suspend(() => {
    const item = unswept(w, projectId, branchReviews(w, projectId), branch);
    if (item === undefined) return Effect.succeed(false);
    const archive = archiveWhenFinished(w, projectId, branch, { txId: sweepKey(item.id), item: item.id });
    return Effect.onExit(archive, (exit) => Effect.sync(() => (exit._tag === "Success" && exit.value ? undefined : w.sweeps.markTried(item.id))));
  });
}

/** The load sweep of a project: the roots it archived. Never fails. */
export function sweepArchives(w: ReviewWorkflow, projectId: string): Effect.Effect<ReadonlyArray<string>> {
  const task = Effect.gen(function* () {
    if (!w.writersBound) return [] as ReadonlyArray<string>;
    const branches = yield* w.engine.branches(projectId);
    const items = branchReviews(w, projectId);
    const candidates = branches
      .filter((b) => b.state !== "archived" && CREDENTIAL_AUTHOR.test(b.createdBy))
      .flatMap((b) => {
        const item = unswept(w, projectId, items, b.id);
        return item === undefined ? [] : [{ branch: b.id, item, at: item.closedAt ?? 0, tried: w.sweeps.tried(item.id) }];
      })
      // Tried ones last, then newest merge first.
      .sort((a, b) => Number(a.tried) - Number(b.tried) || b.at - a.at || (b.item.id > a.item.id ? 1 : b.item.id < a.item.id ? -1 : 0))
      .slice(0, SWEEP_MAX);
    const archived: string[] = [];
    for (const c of candidates) {
      const done = yield* Effect.catch(sweepRoot(w, projectId, c.branch), (e) =>
        Effect.sync(() => (w.warn(`cannot archive root ${c.branch} of project ${projectId} in the sweep: ${e.message}`), false)),
      );
      if (done) archived.push(c.branch);
    }
    return archived as ReadonlyArray<string>;
  });
  const failed = (why: string) => Effect.sync(() => (w.warn(`the archive sweep of project ${projectId} failed: ${why}`), [] as ReadonlyArray<string>));
  return task.pipe(
    Effect.catch((e) => failed(e.message)),
    Effect.catchDefect((d) => failed(String(d))),
  );
}

/** The request trigger's detached sweeps (#367 path 3). */
export class Sweeps {
  readonly #w: ReviewWorkflow;
  readonly #pending = new Set<Promise<void>>();
  /** Merged items whose root this server swept without archiving it (refused, records left, a busy mark). */
  readonly #tried = new Set<string>();

  constructor(w: ReviewWorkflow) {
    this.#w = w;
  }

  /** Whether this server swept item `itemId`'s root without archiving it: a load plans it after the others. */
  tried(itemId: string): boolean {
    return this.#tried.has(itemId);
  }

  markTried(itemId: string): void {
    this.#tried.add(itemId);
  }

  /**
   * A request of `source` (an id) released its mark: when the rule's cheap part holds (so not
   * after a request that opened or answered an open item, nor for a source never merged), the
   * root's sweep runs detached, a failure a warning. Never fails, never waits.
   */
  afterRequest(projectId: string, source: string): Effect.Effect<void> {
    return Effect.sync(() => {
      const w = this.#w;
      if (!w.writersBound) return;
      try {
        if (unswept(w, projectId, branchReviews(w, projectId), source) === undefined) return;
      } catch {
        return;
      }
      const run = Effect.catchCause(Effect.asVoid(sweepRoot(w, projectId, source)), (cause) => Effect.sync(() => w.warn(`cannot archive root ${source} of project ${projectId} after a request: ${String(cause)}`)));
      const tracked: Promise<void> = Effect.runPromise(run)
        .catch(() => undefined)
        .finally(() => this.#pending.delete(tracked));
      this.#pending.add(tracked);
    });
  }

  /** Resolves once every sweep started so far has finished. */
  async settled(): Promise<void> {
    while (this.#pending.size > 0) await Promise.allSettled([...this.#pending]);
  }
}

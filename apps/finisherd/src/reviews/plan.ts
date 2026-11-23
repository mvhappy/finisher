// A branch review's change list (5E plan Decisions 7 and 9): fin-store's `ReviewPlan`, derived at
// the item's snapshot of both heads and never stored. It is cached in memory per `(item, author,
// snapshot)` (the newest `PLAN_CACHE_MAX`) and planned again on a miss.
//
// A plan made now matches the snapshot when both heads have the same seq and hash; otherwise the
// item is stale. A stale item's list is the cached one, or, after a miss, the plan made now
// without the source records above the snapshot's source seq: what the item's merge could still
// copy (`sourceUpTo`), which is what a decision may name.
//
// An author's item (arch D42, #307) covers its scope (`scopeOf`): its author's records, and every
// other record while no other session wrote the source (no other session's record on it up to
// the snapshot, and none the agent store recorded on that root: `RecordedWriters`, since the plan
// lists only records past the common point with the target, cut at the snapshot and at its
// cap). Every reader takes it from `Planner.scope`, so they agree. Its change list is planned
// twice, unlimited to learn the scope, then with the scope's origins as `include`, so another
// author's record is `excluded`/`NOT_INCLUDED` and a dependency on one `dependsOnSkipped` before
// the merge, which names the same origins (§8.4).
import type { FinError, ReviewItem, Snapshot } from "@finisher/contracts";
import type { BranchView, CommittedTx, EntryStatus, ReviewEntry, ReviewPlan } from "@finisher/core-types";
import { Effect } from "effect";
import type { CallMeta } from "../diagnostics.ts";
import type { HistoryOp, HistoryPayload } from "../history.ts";
import type { ProjectRegistryShape } from "../projects.ts";
import { retryBusy } from "../busy-retry.ts";
import { finError } from "../errors.ts";

/** Change lists kept in memory (Decision 9). */
export const PLAN_CACHE_MAX = 64;

/** What the workflow needs of the project registry: reads, the plan, and the three writes it makes. */
export interface ReviewEngine {
  readonly resolveBranch: (projectId: string, ref: string) => Effect.Effect<string, FinError>;
  /** Every branch, archived ones too. */
  readonly branches: (projectId: string) => Effect.Effect<ReadonlyArray<BranchView>, FinError>;
  /** `include`: the origins a limited merge would name (absent: no limit). */
  readonly plan: (projectId: string, from: string, into: string, include?: ReadonlyArray<string>) => Effect.Effect<ReviewPlan, FinError>;
  /**
   * The drop records of a branch's whole lineage (each ancestor's up to its fork, then its own),
   * oldest first, read a page at a time (NODE-5); `undrop.ts` reads who dropped an origin.
   */
  readonly drops: (projectId: string, branch: string) => Effect.Effect<ReadonlyArray<CommittedTx>, FinError>;
  /** A write through the registry's one path (the commit lock, the hubs, the guard in `meta`). */
  readonly write: (projectId: string, op: Extract<HistoryOp, "merge" | "dropMany" | "branchSet">, payload: HistoryPayload, meta: CallMeta) => Effect.Effect<unknown, FinError>;
}

/** Records per read of a lineage (`dropsOf`). */
export const RECORDS_PAGE = 512;

/**
 * The drop records of `branch`'s lineage, read `RECORDS_PAGE` at a time through the registry's
 * `on` (NODE-5: call accounting, the reopen retry, eviction); only the drops are kept. A rewind
 * between two pages (another generation) reads the lineage again, at most three times.
 */
export function dropsOf(registry: Pick<ProjectRegistryShape, "on">, projectId: string, branch: string): Effect.Effect<ReadonlyArray<CommittedTx>, FinError> {
  type Page = { generation: { incarnation: string; n: number }; ops: CommittedTx[] };
  const pass = Effect.gen(function* () {
    const drops: CommittedTx[] = [];
    let after = 0;
    let first: Page["generation"] | undefined;
    for (;;) {
      const page = yield* retryBusy(registry.on<Page>(projectId, (e) => e.opsSinceAt(branch, after, RECORDS_PAGE)));
      first ??= page.generation;
      if (page.generation.incarnation !== first.incarnation || page.generation.n !== first.n) return undefined;
      if (page.ops.length === 0) return drops;
      for (const r of page.ops) if (r.link?.kind === "drop") drops.push(r);
      after = page.ops[page.ops.length - 1]!.rev;
    }
  });
  return Effect.gen(function* () {
    for (let i = 0; i < 3; i++) {
      const drops = yield* pass;
      if (drops !== undefined) return drops;
    }
    return yield* Effect.fail(finError("HISTORY_REWOUND", `the history of ${branch} kept changing while it was read`, { branch, rev: 0, reason: "GENERATION" }, "try again"));
  });
}

export function registryEngine(registry: Pick<ProjectRegistryShape, "resolveBranch" | "branches" | "history" | "on">): ReviewEngine {
  return {
    drops: (projectId, branch) => dropsOf(registry, projectId, branch),
    resolveBranch: registry.resolveBranch,
    branches: (projectId) => Effect.map(registry.branches(projectId, true), (r) => r.branches),
    plan: (projectId, from, into, include) => registry.history(projectId, "reviewPlan", { projectId, from, into, ...(include === undefined ? {} : { include: [...include] }) }),
    write: registry.history,
  };
}

/** Statuses of entries a merge would still have to decide about (not present, not dropped). */
const UNDECIDABLE: ReadonlySet<EntryStatus> = new Set<EntryStatus>(["alreadyPresent", "dropped"]);

/** Whether an entry is still open: neither on the target already nor dropped for it. */
export const isOpenEntry = (e: { readonly status: EntryStatus }): boolean => !UNDECIDABLE.has(e.status);

/**
 * A plan entry with the record's `stack` (#309): fin-core's `ReviewEntry` has the member, and it
 * arrives in `@finisher/core-types` with the next type regeneration, which makes this
 * intersection redundant.
 */
export type Entry = ReviewEntry & { readonly stack?: string };

/**
 * Whose an entry is for review scope: the undo stack it acts on (`stack`, set only on an undo or
 * redo record written on another stack than its author's: a rollback), else its author. A
 * rollback's undo of a session's edits is the session's, whoever wrote it (#309).
 */
export const ownerOf = (e: Entry): string => e.stack ?? e.author;

/** A session's record author, `agent:<role>:<sessionId>` (`sessionAuthor`), not a credential's `agent:<id>`. */
export const SESSION_AUTHOR = /^agent:[^:]+:[^:]+$/;

/** The record author's session id (`agent:<role>:<sessionId>`), else undefined. */
export const sessionIdOf = (author: string): string | undefined => (SESSION_AUTHOR.test(author) ? author.split(":")[2] : undefined);

/**
 * The sessions that wrote a root branch: any `session_txs` row whose `rootBranch` it is, whatever
 * its outcome (the agent store's, bound late; unbound: none). Session ids.
 */
export type RecordedWriters = (projectId: string, branch: string) => ReadonlyArray<string>;

/** What a review item covers of a plan (`scopeOf`). */
export interface Scope {
  /** Every entry: an author-less item, or no other session's record on the source. */
  readonly whole: boolean;
  readonly covers: (e: ReviewEntry) => boolean;
  /** The origins every entry of which it covers: what its decisions, merge and drops may name. */
  readonly origins: ReadonlySet<string>;
}

/**
 * An item's scope in `plan` (#307): author-less, the whole branch; an author's, the whole branch
 * while no entry of the source branch itself is another session's (a person's record, a
 * credential's, a merge copy and an ancestor's record do not count) and `recorded` (the
 * sessions that wrote the root) names no other session, else strictly the entries whose owner
 * (`ownerOf`: the stack an undo or redo acts on, else the author) is the item's: a rollback's
 * undo on the session's stack is the session's (#309). Readers call it through `Planner.scope`.
 */
export function scopeOf(item: { readonly author?: string | undefined }, plan: ReviewPlan, recorded: ReadonlyArray<string> = []): Scope {
  const author = item.author;
  const own = author === undefined ? undefined : sessionIdOf(author);
  // A truncated list cannot show that the source has one writer: an author's item is then strict.
  const strict =
    author !== undefined &&
    (plan.truncated ||
      plan.entries.some((e) => e.branch === plan.source.branch && ownerOf(e) !== author && SESSION_AUTHOR.test(ownerOf(e))) ||
      recorded.some((id) => id !== own));
  const covers = strict ? (e: ReviewEntry) => ownerOf(e) === author : () => true;
  const all = new Map<string, boolean>();
  for (const e of plan.entries) all.set(e.origin, (all.get(e.origin) ?? true) && covers(e));
  return { whole: !strict, covers, origins: new Set([...all].filter(([, mine]) => mine).map(([o]) => o)) };
}

/** Times an author's item is planned again when a head moved between its two plans. */
export const REPLAN_TRIES = 3;

/** What `Planner.of` plans: a pair, and the item's author (absent: the whole branch). */
export interface PlanTarget {
  readonly id?: string;
  readonly projectId: string;
  readonly source: string;
  readonly target: string;
  readonly author?: string | undefined;
}

const sameHeads = (a: ReviewPlan, b: ReviewPlan) =>
  a.source.seq === b.source.seq && (a.source.hash ?? null) === (b.source.hash ?? null) && a.target.seq === b.target.seq && (a.target.hash ?? null) === (b.target.hash ?? null);

/** The snapshot a plan was made at. */
export function snapshotOf(plan: ReviewPlan, plannedAt: number): Snapshot {
  return {
    sourceSeq: plan.source.seq,
    ...(plan.source.hash == null ? {} : { sourceHash: plan.source.hash }),
    targetSeq: plan.target.seq,
    ...(plan.target.hash == null ? {} : { targetHash: plan.target.hash }),
    plannedAt,
  };
}

/** Same heads: seqs and hashes (`plannedAt` ignored), so a rewind to the same seq is caught. */
export function sameSnapshot(a: Snapshot, b: Snapshot): boolean {
  return a.sourceSeq === b.sourceSeq && (a.sourceHash ?? null) === (b.sourceHash ?? null) && a.targetSeq === b.targetSeq && (a.targetHash ?? null) === (b.targetHash ?? null);
}

/**
 * The origins of `origins` that `plan` (a fresh one) holds an entry of another owner for (`ownerOf`): a
 * rewind remade the source under an origin an author's item listed (#307). Empty for an
 * author-less item.
 */
export function foreignOrigins(item: { readonly author?: string | undefined }, plan: ReviewPlan, origins: Iterable<string>): string[] {
  if (item.author === undefined) return [];
  const want = new Set(origins);
  const out = new Set<string>();
  for (const e of plan.entries) if (want.has(e.origin) && ownerOf(e) !== item.author) out.add(e.origin);
  return [...out].sort();
}

/** `REVIEW_STALE {reason: scopeChanged}`: an origin to be merged or dropped is no longer only the item author's. */
export const scopeChanged = (itemId: string, txIds: ReadonlyArray<string>): FinError =>
  finError(
    "REVIEW_STALE",
    "transaction(s) the review lists are now another author's",
    { itemId, reason: "scopeChanged", txIds: [...txIds] },
    "Refresh the review, check what it lists, then decide or merge again.",
  );

/**
 * `REVIEW_STALE {reason: rewound}` for fin-store's `HISTORY_REWOUND` (#355): the source was rewound
 * between the fresh plan whose generation a merge or drop pinned (`sourceGeneration`) and the
 * store's write, which wrote nothing.
 */
export const whenRewound =
  (itemId: string) =>
  (e: FinError): FinError =>
    e.code !== "HISTORY_REWOUND"
      ? e
      : finError("REVIEW_STALE", "the source branch was rewound since the review last checked it", { itemId, reason: "rewound" }, "Refresh the review, check what it lists, then decide or merge again.");

/** The plan without the source branch's records above `sourceSeq` (the merge's `sourceUpTo`). */
export function restrict(plan: ReviewPlan, sourceSeq: number): ReviewPlan {
  const source = plan.source.branch;
  return { ...plan, entries: plan.entries.filter((e) => e.branch !== source || e.seq <= sourceSeq) };
}

const keyOf = (s: Snapshot) => `${s.sourceSeq}:${s.sourceHash ?? ""}:${s.targetSeq}:${s.targetHash ?? ""}`;

/** What a change list is kept for: an item and the author it was planned as (absent: the whole branch). */
export interface Keyed {
  readonly id: string;
  readonly author?: string | undefined;
}

/**
 * The newest `max` change lists by `(item, author, snapshot)`. The author is in the key, so a
 * list planned for an item while it was author-less is never served to it once adopted (#354).
 */
export class PlanCache {
  readonly #max: number;
  readonly #plans = new Map<string, ReviewPlan>();

  constructor(max = PLAN_CACHE_MAX) {
    this.#max = max;
  }

  get(item: Keyed, s: Snapshot): ReviewPlan | undefined {
    const k = `${item.id}|${item.author ?? ""}|${keyOf(s)}`;
    const plan = this.#plans.get(k);
    if (plan !== undefined) {
      this.#plans.delete(k);
      this.#plans.set(k, plan);
    }
    return plan;
  }

  set(item: Keyed, s: Snapshot, plan: ReviewPlan): void {
    const k = `${item.id}|${item.author ?? ""}|${keyOf(s)}`;
    this.#plans.delete(k);
    this.#plans.set(k, plan);
    while (this.#plans.size > this.#max) this.#plans.delete(this.#plans.keys().next().value as string);
  }

  /** Drops every list of `itemId` (an adopted item's whole-branch lists: `ReviewWorkflow.request`). */
  forget(itemId: string): void {
    for (const k of [...this.#plans.keys()]) if (k.startsWith(`${itemId}|`)) this.#plans.delete(k);
  }

  get size(): number {
    return this.#plans.size;
  }
}

/** Plans for review items: fresh ones, and the change list at an item's snapshot. */
export class Planner {
  readonly engine: ReviewEngine;
  readonly cache: PlanCache;
  /** Plans made (tests: a cache hit makes none). */
  planned = 0;
  #recorded: RecordedWriters = () => [];
  /** Whether each author's plan `of` made was planned as the whole branch (its scope then). */
  readonly #plannedWhole = new WeakMap<ReviewPlan, boolean>();

  constructor(engine: ReviewEngine, cache = new PlanCache()) {
    this.engine = engine;
    this.cache = cache;
  }

  /** The agent store's writers of a root, once it is built (`ReviewWorkflow.bindWriters`). */
  bindRecorded(port: RecordedWriters): void {
    this.#recorded = port;
  }

  /** The sessions that wrote `branch` (an id) as their root; none while unbound. */
  recorded(projectId: string, branch: string): ReadonlyArray<string> {
    return this.#recorded(projectId, branch);
  }

  /** `item`'s scope in `plan`, with the root's recorded writers: the one every reader uses. */
  scope(item: { readonly projectId: string; readonly author?: string | undefined }, plan: ReviewPlan): Scope {
    return scopeOf(item, plan, item.author === undefined ? [] : this.recorded(item.projectId, plan.source.branch));
  }

  /**
   * Fails `REVIEW_STALE {scopeChanged}` when an author's item in a strict scope (`scope`, or
   * the scope in `fresh` now) is about to merge or drop an origin that `fresh` holds another
   * author's entry for.
   */
  ownOrigins(item: ReviewItem, scope: Scope, fresh: ReviewPlan, origins: Iterable<string>): Effect.Effect<void, FinError> {
    if (item.author === undefined || (scope.whole && this.scope(item, fresh).whole)) return Effect.void;
    const foreign = foreignOrigins(item, fresh, origins);
    return foreign.length === 0 ? Effect.void : Effect.fail(scopeChanged(item.id, foreign));
  }

  /** A plan of `source` into `target` at their heads now. */
  now(projectId: string, source: string, target: string): Effect.Effect<ReviewPlan, FinError> {
    return Effect.suspend(() => {
      this.planned++;
      return this.engine.plan(projectId, source, target);
    });
  }

  /**
   * The change list of `t` at both heads now: author-less, the plan; an author's, planned
   * unlimited, then (when its scope is not the whole branch) with `include` the scope's origins
   * not already on the target. Heads that move between the two are planned again, at most
   * `REPLAN_TRIES` times, then `REVIEW_STALE {reason: replan}`. `upTo`: the scope is read from
   * the source's records up to that seq (an item's snapshot), as every other reader reads it.
   */
  of(t: PlanTarget, upTo?: number): Effect.Effect<ReviewPlan, FinError> {
    if (t.author === undefined) return this.now(t.projectId, t.source, t.target);
    const self = this;
    return Effect.gen(function* () {
      for (let i = 0; i < REPLAN_TRIES; i++) {
        const whole = yield* self.now(t.projectId, t.source, t.target);
        const scope = self.scope(t, upTo === undefined ? whole : restrict(whole, upTo));
        if (scope.whole) {
          self.#plannedWhole.set(whole, true);
          return whole;
        }
        const include = [...new Set(whole.entries.filter((e) => e.status !== "alreadyPresent" && scope.origins.has(e.origin)).map((e) => e.origin))].sort();
        const limited = yield* Effect.suspend(() => {
          self.planned++;
          return self.engine.plan(t.projectId, t.source, t.target, include);
        });
        if (sameHeads(whole, limited)) {
          self.#plannedWhole.set(limited, false);
          return limited;
        }
      }
      return yield* Effect.fail(
        finError(
          "REVIEW_STALE",
          "the branch kept moving while the review was planned",
          { ...(t.id === undefined ? {} : { itemId: t.id }), source: t.source, target: t.target, reason: "replan" },
          "Try again once the branch's writers pause.",
        ),
      );
    });
  }

  /** Keeps `plan` as the change list of `item` (as its author) at `snapshot`. */
  remember(item: Keyed, snapshot: Snapshot, plan: ReviewPlan): void {
    this.cache.set(item, snapshot, plan);
  }

  /** Drops the item's cached lists: they were planned under another scope (#354's adoption). */
  forget(itemId: string): void {
    this.cache.forget(itemId);
  }

  /**
   * The change list at the item's snapshot and whether either head moved since. A cache hit
   * (an author's list only while its scope is the one it was planned under) compares the heads'
   * seqs with the branch list (no plan; there is no cheap read of a head's
   * hash, so a rewind to the same seq is seen only on a miss); a miss plans now and compares seqs
   * and hashes. `approximate`: a miss whose source moved, so the list is the plan now cut at the
   * snapshot's source seq and may hold records the snapshot never had (a rewind re-resolved at
   * or below that seq).
   */
  atSnapshot(item: ReviewItem): Effect.Effect<{ readonly plan: ReviewPlan; readonly stale: boolean; readonly approximate: boolean }, FinError> {
    const { snapshot, source, target } = item;
    if (snapshot === undefined || source === undefined || target === undefined) {
      return Effect.die(new Error(`review item ${item.id} has no snapshot to plan at`));
    }
    const cached = this.cache.get(item, snapshot);
    // A list planned under another scope than the item's now (a co-writer's first record since)
    // is planned again, so the list and the decisions on it agree.
    const planned = cached === undefined || item.author === undefined ? undefined : this.#plannedWhole.get(cached);
    if (cached !== undefined && (planned === undefined || planned === this.scope(item, cached).whole)) {
      return Effect.map(this.engine.branches(item.projectId), (branches) => {
        const head = (id: string) => branches.find((b) => b.id === id)?.head;
        return { plan: cached, stale: head(source) !== snapshot.sourceSeq || head(target) !== snapshot.targetSeq, approximate: false };
      });
    }
    return Effect.map(this.of({ id: item.id, projectId: item.projectId, source, target, author: item.author }, snapshot.sourceSeq), (plan) => {
      const now = snapshotOf(plan, snapshot.plannedAt);
      if (sameSnapshot(now, snapshot)) {
        this.remember(item, snapshot, plan);
        return { plan, stale: false, approximate: false };
      }
      const sourceMoved = now.sourceSeq !== snapshot.sourceSeq || (now.sourceHash ?? null) !== (snapshot.sourceHash ?? null);
      return { plan: restrict(plan, snapshot.sourceSeq), stale: true, approximate: sourceMoved };
    });
  }

  /**
   * Where each origin of the item's change list stands now (a fresh plan cut at the snapshot's
   * source seq): `open` (a merge would still copy it), `present` or `dropped`. An origin with
   * one open entry is open. Decisions and merges read drops from here, never from the cached
   * snapshot list, which a later drop or undrop does not change.
   */
  statusNow(item: ReviewItem): Effect.Effect<ReadonlyMap<string, "open" | "present" | "dropped">, FinError> {
    return Effect.map(this.standing(item), (s) => s.status);
  }

  /** `statusNow`, with the fresh plan it read, cut at the snapshot's source seq (`ownOrigins`). */
  standing(item: ReviewItem): Effect.Effect<{ readonly status: ReadonlyMap<string, "open" | "present" | "dropped">; readonly plan: ReviewPlan }, FinError> {
    return Effect.flatMap(this.now(item.projectId, item.source!, item.target!), (plan) => {
      // A cut list cannot say where the origins past it stand: never guess them not open.
      if (plan.truncated) {
        return Effect.fail(finError("REVIEW_STALE", "the branch has more transactions than one review plans", { itemId: item.id, reason: "truncated" }, "Merge or review the branch in smaller parts."));
      }
      const out = new Map<string, "open" | "present" | "dropped">();
      const cut = restrict(plan, item.snapshot!.sourceSeq);
      for (const e of cut.entries) {
        const s = e.status === "alreadyPresent" ? "present" : e.status === "dropped" ? "dropped" : "open";
        if (out.get(e.origin) !== "open") out.set(e.origin, s);
      }
      return Effect.succeed({ status: out, plan: cut });
    });
  }
}

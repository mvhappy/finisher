// The branch review workflow (5E plan Decisions 9, 12–15, 20; spec §8.2): request, refresh, get,
// comment, decide and close; the merge is `merge.ts`. A person decides each origin transaction
// of the change list planned at the item's snapshot. A rejection is a `drop` record on the
// target, written before the item changes, so it outlives the item, a move and a rebuild.
//
// Every write goes through the project registry with the chain's guard (`Caller.meta`), so
// protected branches and branch limits hold inside the store's transaction too. The chain holds
// the project's policy gate shared for `review.decide|merge|close` until they answer; nothing
// here takes it again. Review text never goes into an error, an audit row or the journal
// (`reason` alone, training only: `verdicts.ts`).
//
// Per author (arch D42, #307): a session's request for its own root opens its author's item;
// decisions, merges and a rejection's drops name only the origins of the item's scope
// (`Planner.scope`), and refuse an origin a rewind made another author's (`scopeChanged`). An
// author-less item the session asked for before reviews 0003 is adopted as its author's
// (`adopt.ts`, #354), never while an operation that read its scope is in flight (`hold`); an
// author-less item reopens for the session whose record author made its source (#353).
//
// A request runs with its source marked shared (`marks.ts`, #352): a last writer's end archives
// a root only while no request of it is in flight, and a request that starts during that archive
// waits for it, so it never opens an item on a root archived under it; once it released the mark,
// the root's archive sweep may run detached (`sweep.ts`, #367).
import type { FinError, Principal, ReviewItem, ReviewView, Snapshot } from "@finisher/contracts";
import { REVIEW_OPEN_STATES } from "@finisher/contracts";
import type { CommittedTx, Generation, ReviewPlan } from "@finisher/core-types";
import { Effect } from "effect";
import { authorOf } from "../chain/policy.ts";
import { adoptable, settle } from "./adopt.ts";
import { archiveAtLastEnd } from "./archive.ts";
import { SourceMarks } from "./marks.ts";
import { Sweeps } from "./sweep.ts";
import { observeArchived, observeMerge } from "./conflicts.ts";
import type { Audit } from "../control/audit.ts";
import { ulid } from "../control/ulid.ts";
import { type CallMeta, type PolicyActor, policyVerdict } from "../diagnostics.ts";
import { finError, toFinError } from "../errors.ts";
import { dropPayload } from "../history.ts";
import { isOpenEntry, Planner, type RecordedWriters, type ReviewEngine, restrict, sameSnapshot, snapshotOf, whenRewound } from "./plan.ts";
import type { ReviewClose, ReviewCommentReq, ReviewDecide, ReviewRequest } from "./requests.ts";
import type { DecisionInput, ReviewStore } from "./store.ts";
import { auditCancelled, dropIndex, dropUnknown, isReviewsOwn, NO_DROPS, othersDrops, reviewDrops } from "./undrop.ts";
import { NO_VERDICTS, type ReviewVerdictSink, type ReviewVerdictValue, verdictBy, verdictEntries } from "./verdicts.ts";

/** fin-core's `MAX_DROP_IDS`: origins one `drop` record names, drops and undrops together. */
export const DROP_RECORD_MAX = 4096;

/** The txIds of the records among `written` that drop (not only undrop): the review's own drops (`dropTxs`). */
const ownDropTxs = (written: ReadonlyArray<CommittedTx>): ReadonlyArray<string> =>
  written.filter((w) => w.link?.kind === "drop" && (w.link as { drops?: ReadonlyArray<string> }).drops !== undefined).map((w) => w.tx.txId);

/** The principal of the server-internal auto-merge actor (`auto-merge.ts`): never a connection's. */
export interface PolicyPrincipal {
  readonly kind: "policy";
  readonly id: "autoMerge";
}

/** Who calls: the principal, the call's actor with the chain's guard, the author its records carry. */
export interface Caller {
  readonly principal: Principal | PolicyPrincipal;
  readonly meta: CallMeta;
  /** The chain's stamp for a credential, else `<kind>:<id>`. */
  readonly author: string;
  /** The transport, or `internal` for the policy actor (never audited as a transport). */
  readonly transport: string;
  /** Set only for the auto-merge policy's actor (Decision 19): its verdicts say `by: policy`, `via: autoMerge`. */
  readonly internal?: PolicyActor | undefined;
  /** An agent session's record author and root branch (#307), from the server's session, never a payload. */
  readonly session?: { readonly author: string; readonly root: string } | undefined;
}

/** The record authors of the live writer sessions of a branch (arch D42): the archive check's. */
export type LiveWriters = (projectId: string, branch: string) => ReadonlyArray<string>;

export interface WorkflowDeps {
  readonly store: ReviewStore;
  readonly engine: ReviewEngine;
  readonly audit?: Pick<Audit, "append"> | undefined;
  readonly verdicts?: ReviewVerdictSink | undefined;
  readonly clock?: (() => number) | undefined;
  /** Where a warning goes (stderr by default): what failed beside an answer that stands. */
  readonly warn?: ((message: string) => void) | undefined;
  /** `e` under the project's policy gate held shared (the service's `gate.shared`); by default `e` alone. */
  readonly underPolicy?: (<A, E>(projectId: string, e: Effect.Effect<A, E>) => Effect.Effect<A, E>) | undefined;
}

const warnStderr = (m: string) => void process.stderr.write(`finisherd: warning: ${m}\n`);

export type { ReviewClose, ReviewCommentReq, ReviewDecide, ReviewRequest } from "./requests.ts";

/** A merge's outcome as `observeMerge` hears it (Task 8): the report, or the error that refused it. */
export type MergeOutcome = { readonly report: unknown } | { readonly error: FinError };

export const principalKey = (p: { readonly kind: string; readonly id: string }): string => `${p.kind}:${p.id}`;

/** A caller of `principal` (a read: no guard); `author` defaults to `<kind>:<id>`. */
export function callerOf(principal: Principal, meta: CallMeta, transport: string, author?: unknown): Caller {
  return { principal, meta, transport, author: typeof author === "string" && author.length > 0 ? author : authorOf(principal) };
}

export const reviewNotFound = (itemId: string): FinError =>
  finError("REVIEW_NOT_FOUND", "no such review item", { itemId }, "Check the item's id with a list of the project's reviews.");

export const wrongKind = (item: ReviewItem): FinError =>
  finError("INVALID_REQUEST", `a ${item.kind} item is not decided or merged this way`, { field: "itemId", reason: "kind", kind: item.kind }, "Close the item instead.");

export const reviewClosed = (item: ReviewItem): FinError =>
  finError("REVIEW_CLOSED", `the review item is ${item.state}`, { itemId: item.id, state: item.state }, "Open a new review for the branch to decide more of it.");

/** Store calls throw `FinError`s: as an Effect. */
export const sync = <A>(f: () => A): Effect.Effect<A, FinError> => Effect.try({ try: f, catch: toFinError });

const isOpen = (item: ReviewItem) => REVIEW_OPEN_STATES.includes(item.state);

/** `REVIEW_STALE {reason: replan}`: the branch kept moving while an author's item was planned. */
export const isReplan = (e: FinError): boolean => e.code === "REVIEW_STALE" && (e.details as { reason?: unknown } | null)?.reason === "replan";

/** The distinct origins of the plan's entries that are still open (not on the target, not dropped). */
export function openOrigins(plan: ReviewPlan): ReadonlyArray<string> {
  return [...new Set(plan.entries.filter(isOpenEntry).map((e) => e.origin))];
}

/**
 * `REVIEW_STALE {reason: replan}` unless the stored item still has the author `item` was planned
 * with: a merge or a rejection's drops re-check it after their last wait, before they write (#354).
 */
export function authorUnchanged(w: ReviewWorkflow, item: ReviewItem): Effect.Effect<void, FinError> {
  return Effect.suspend(() =>
    w.store.get(item.id)?.author === item.author
      ? Effect.void
      : Effect.fail(finError("REVIEW_STALE", "the review's author changed while it was planned", { itemId: item.id, reason: "replan" }, "Read the review again, then decide or merge.")),
  );
}

/** An item's pair and author, as `Planner.of` plans it. */
const planTarget = (item: ReviewItem) => ({ id: item.id, projectId: item.projectId, source: item.source!, target: item.target!, author: item.author });

export class ReviewWorkflow {
  readonly store: ReviewStore;
  readonly planner: Planner;
  readonly audit: Pick<Audit, "append"> | undefined;
  readonly verdicts: ReviewVerdictSink;
  readonly clock: () => number;
  readonly warn: (message: string) => void;
  readonly underPolicy: <A, E>(projectId: string, e: Effect.Effect<A, E>) => Effect.Effect<A, E>;
  #writers: LiveWriters | undefined;
  /** Requests and re-derivations against a last writer's end archive, per source (#352). */
  readonly marks = new SourceMarks();
  /** The archive sweeps a request started (#367). */
  readonly sweeps: Sweeps = new Sweeps(this);
  /** Operations in flight per item id (`hold`). */
  readonly #busy = new Map<string, number>();

  constructor(deps: WorkflowDeps) {
    this.store = deps.store;
    this.planner = new Planner(deps.engine);
    this.audit = deps.audit;
    this.verdicts = deps.verdicts ?? NO_VERDICTS;
    this.clock = deps.clock ?? Date.now;
    this.warn = deps.warn ?? warnStderr;
    this.underPolicy = deps.underPolicy ?? ((_projectId, e) => e);
  }

  get engine(): ReviewEngine {
    return this.planner.engine;
  }

  /**
   * The agent side's live writers and the sessions it recorded on each root, once it is built
   * (`startAgentReviews`, as `ReviewLink.bind`).
   */
  bindWriters(port: LiveWriters, recorded?: RecordedWriters): void {
    this.#writers = port;
    if (recorded !== undefined) this.planner.bindRecorded(recorded);
  }

  /** Whether the agent side bound its live writers (`bindWriters`): no archive sweep before (#367). */
  get writersBound(): boolean {
    return this.#writers !== undefined;
  }

  /** The live writers' record authors of `branch` (an id); none while unbound. */
  liveWriters(projectId: string, branch: string): ReadonlyArray<string> {
    return this.#writers?.(projectId, branch) ?? [];
  }

  /**
   * Runs `e` with `itemId` held. Every operation that reads an item's scope, waits, then writes
   * or remembers a list for it (a merge, a close, a decision, a refresh, a read) holds it, and
   * an item held is never adopted (#354), so none of them acts on an author it did not read.
   */
  hold<A, E>(itemId: string, e: Effect.Effect<A, E>): Effect.Effect<A, E> {
    return Effect.acquireUseRelease(
      Effect.sync(() => void this.#busy.set(itemId, (this.#busy.get(itemId) ?? 0) + 1)),
      () => e,
      () =>
        Effect.sync(() => {
          const n = (this.#busy.get(itemId) ?? 1) - 1;
          if (n > 0) this.#busy.set(itemId, n);
          else this.#busy.delete(itemId);
        }),
    );
  }

  /** Whether an operation holds `itemId` (`hold`). */
  busy(itemId: string): boolean {
    return this.#busy.has(itemId);
  }

  /** The item, or `REVIEW_NOT_FOUND`. */
  item(itemId: string): Effect.Effect<ReviewItem, FinError> {
    return Effect.suspend(() => {
      const item = this.store.get(itemId);
      return item === undefined ? Effect.fail(reviewNotFound(itemId)) : Effect.succeed(item);
    });
  }

  /** An open `branchReview`: other kinds are `INVALID_REQUEST {reason: kind}`, closed ones `REVIEW_CLOSED`. */
  openBranchReview(itemId: string): Effect.Effect<ReviewItem, FinError> {
    return Effect.flatMap(this.item(itemId), (item) => {
      if (item.kind !== "branchReview") return Effect.fail(wrongKind(item));
      return isOpen(item) ? Effect.succeed(item) : Effect.fail(reviewClosed(item));
    });
  }

  /** `expect` must be the item's snapshot (seqs and hashes): `REVIEW_STALE` with the item's change list otherwise. */
  checkExpect(item: ReviewItem, expect: Snapshot): Effect.Effect<void, FinError> {
    if (item.snapshot !== undefined && sameSnapshot(item.snapshot, expect)) return Effect.void;
    return Effect.flatMap(this.view(item), (view) =>
      Effect.fail(
        finError(
          "REVIEW_STALE",
          "the review changed since it was read",
          { itemId: item.id, snapshot: item.snapshot ?? null, stale: view.stale, plan: view.plan ?? null },
          "Read the review again and decide on what it lists now.",
        ),
      ),
    );
  }

  /**
   * The item with its change list at its snapshot, `stale`, its decisions and comments. An
   * author's item whose branch kept moving while it was planned again (`REVIEW_STALE {replan}`)
   * is answered `stale` with no list, so a decision that was written still answers.
   */
  view(item: ReviewItem): Effect.Effect<ReviewView, FinError> {
    const rest = { decisions: [...this.store.decisions(item.id).values()], comments: this.store.comments(item.id) };
    if (item.kind !== "branchReview" || item.snapshot === undefined) return Effect.succeed({ item, stale: false, ...rest });
    const planned = Effect.map(this.planner.atSnapshot(item), ({ plan, stale }): ReviewView => ({ item, stale, plan, ...rest }));
    return this.hold(item.id, planned.pipe(Effect.catchIf(isReplan, () => Effect.succeed<ReviewView>({ item, stale: true, ...rest }))));
  }

  get(itemId: string): Effect.Effect<ReviewView, FinError> {
    return this.hold(itemId, Effect.flatMap(this.item(itemId), (item) => this.view(item)));
  }

  /**
   * Whether `c` may hand a `changesRequested` item back: who asked for the review; an author's
   * item, its author; an author-less one, the source's author, the branch's `createdBy` being
   * `authorOf(p)` or the calling session's record author (#353: a session's root and tries carry
   * it). A parent never reopens a co-writer's item on the root it made, unless it asked for it.
   */
  #reopens(c: Caller, item: ReviewItem): Effect.Effect<boolean, FinError> {
    if (item.state !== "changesRequested") return Effect.succeed(false);
    if (item.requestedBy.principal === principalKey(c.principal)) return Effect.succeed(true);
    if (item.author !== undefined) return Effect.succeed(c.session?.author === item.author);
    const p = c.principal;
    if (p.kind === "policy") return Effect.succeed(false);
    const mine = new Set([authorOf(p), ...(c.session === undefined ? [] : [c.session.author])]);
    return Effect.map(this.engine.branches(item.projectId), (bs) => {
      const by = bs.find((b) => b.id === item.source)?.createdBy;
      return by !== undefined && mine.has(by);
    });
  }

  /**
   * Decision 12: plans the change list and opens the item; the open item of the pair answers
   * `existing: true`. A session asking for its own root gets its author's item (#307); with
   * none open, an author-less one it asked for is adopted once planned for it (`adopt.ts`, #354).
   */
  request(c: Caller, req: ReviewRequest): Effect.Effect<{ item: ReviewItem; existing: boolean }, FinError> {
    return Effect.flatMap(this.engine.resolveBranch(req.projectId, req.source), (source) =>
      Effect.ensuring(this.marks.shared(req.projectId, source, this.#request(c, req, source)), this.sweeps.afterRequest(req.projectId, source)),
    );
  }

  #request(c: Caller, req: ReviewRequest, source: string): Effect.Effect<{ item: ReviewItem; existing: boolean }, FinError> {
    const self = this;
    return Effect.gen(function* () {
      const target = yield* self.engine.resolveBranch(req.projectId, req.into ?? "main");
      if (source === target) {
        return yield* Effect.fail(finError("INVALID_REQUEST", "a branch cannot be reviewed into itself", { field: "into", reason: "sameBranch" }, "Name another target branch."));
      }
      const branch = (yield* self.engine.branches(req.projectId)).find((b) => b.id === source);
      if (branch?.state === "archived") {
        return yield* Effect.fail(finError("INVALID_REQUEST", "the source branch is archived", { field: "source", reason: "archived", branch: source }, "Restore the branch first."));
      }
      const author = c.session !== undefined && c.session.root === source ? c.session.author : undefined;
      const existing = self.store.findOpen(req.projectId, "branchReview", source, target, author);
      if (existing !== undefined) {
        // Read again under the hold: an adoption between the lookup and the hold (the fiber may
        // yield there) changed its scope, and the request is looked up afresh.
        const held = yield* self.hold(
          existing.id,
          Effect.suspend(() => {
            const now = self.store.get(existing.id);
            if (now === undefined || now.author !== existing.author || !REVIEW_OPEN_STATES.includes(now.state)) return Effect.succeed(undefined);
            return Effect.flatMap(self.#reopens(c, now), (reopen) => (reopen ? Effect.map(self.#replan(c, now, true), (item) => ({ item, existing: true })) : Effect.succeed({ item: now, existing: true })));
          }),
        );
        return held ?? (yield* self.request(c, req));
      }
      const pair = { projectId: req.projectId, source, target };
      // An item in use is answered unchanged; `settle` checks it again after the plan.
      const old = author === undefined ? undefined : adoptable(self, c, pair);
      if (old !== undefined && self.busy(old.id)) return { item: old, existing: true };
      const plan = yield* self.planner.of({ ...pair, author, ...(old === undefined ? {} : { id: old.id }) });
      const snapshot = snapshotOf(plan, self.clock());
      return yield* sync(() => settle(self, c, req, pair, author, plan, snapshot));
    });
  }

  /** A new snapshot of both heads; `reopen` hands a `changesRequested` item back (`open`). */
  #replan(c: Caller, item: ReviewItem, reopen: boolean): Effect.Effect<ReviewItem, FinError> {
    return Effect.flatMap(this.planner.of(planTarget(item)), (plan) => {
      const snapshot = snapshotOf(plan, this.clock());
      this.planner.remember(item, snapshot, plan);
      const by = principalKey(c.principal);
      return sync(() => (reopen ? this.store.setState(item.id, "open", by, { snapshot }) : this.store.setSnapshot(item.id, snapshot, by)));
    });
  }

  /** Re-plans at both heads now; decisions are keyed by origin and survive it. */
  refresh(c: Caller, itemId: string): Effect.Effect<ReviewView, FinError> {
    const self = this;
    return this.hold(itemId, Effect.gen(function* () {
      const item = yield* self.openBranchReview(itemId);
      const updated = yield* self.#replan(c, item, yield* self.#reopens(c, item));
      return yield* self.view(updated);
    }));
  }

  comment(c: Caller, req: ReviewCommentReq) {
    return Effect.flatMap(this.item(req.itemId), () =>
      Effect.map(
        sync(() =>
          this.store.comment({
            itemId: req.itemId,
            principal: principalKey(c.principal),
            actor: c.meta.actor,
            body: req.body,
            ...(req.at === undefined ? {} : { at: req.at }),
            ...(req.txId === undefined ? {} : { txId: req.txId }),
          }),
        ),
        (comment) => ({ comment }),
      ),
    );
  }

  /**
   * `drop` records on the item's target naming `drops` and `undrops` (at most `DROP_RECORD_MAX`
   * ids each), each audited `history.drop {item, count}`; the records written. Each is pinned to
   * `sourceGeneration` (the fresh plan's, #355) when given: any rewind of the source since is
   * `REVIEW_STALE {rewound}` and that record is not written. Each record is its own store
   * transaction (one for all is #375): when a later one is refused (a rewind, a lease loss, a guard
   * change), the earlier ones stay, valid under the pin when written, and are recorded as the
   * review's own (`recordOwnDrops`, their drop lists only, best effort: a warning when that fails
   * too) before the call fails with that error. `onCommitted` hears each record as it commits (an
   * accept's cancellation audit rows), so a later refusal never loses what it says.
   */
  writeDrops(c: Caller, item: ReviewItem, drops: ReadonlyArray<string>, undrops: ReadonlyArray<string>, sourceGeneration?: Generation, onCommitted: (r: CommittedTx) => void = () => undefined): Effect.Effect<ReadonlyArray<CommittedTx>, FinError> {
    const ids = [...drops.map((id) => ({ id, drop: true })), ...undrops.map((id) => ({ id, drop: false }))];
    const chunks: Array<typeof ids> = [];
    for (let i = 0; i < ids.length; i += DROP_RECORD_MAX) chunks.push(ids.slice(i, i + DROP_RECORD_MAX));
    // Per run: the records this run committed.
    return Effect.suspend(() => {
      const committed: CommittedTx[] = [];
      // Best effort: the refusal is the answer, whatever happens to this record of it.
      const keepOwn = Effect.sync(() => {
        const dropTxs = ownDropTxs(committed);
        if (dropTxs.length === 0) return;
        try {
          this.store.recordOwnDrops(item.id, principalKey(c.principal), dropTxs);
        } catch (e) {
          // A later pending of those origins leaves them dropped: they count as another's.
          this.warn(`review ${item.id}: drop records ${dropTxs.join(", ")} were written but not recorded as the review's own: ${String(e)}`);
        }
      });
      const records = Effect.forEach(chunks, (chunk) => {
        const d = chunk.filter((x) => x.drop).map((x) => x.id);
        const u = chunk.filter((x) => !x.drop).map((x) => x.id);
        const request: { projectId: string; txId: string; author: string; from: string; into: string; drops?: string[]; undrops?: string[]; argsHash?: string; sourceGeneration?: Generation } = {
          projectId: item.projectId,
          txId: `review-${ulid(this.clock())}`,
          author: c.author,
          from: item.source!,
          into: item.target!,
          ...(d.length === 0 ? {} : { drops: d }),
          ...(u.length === 0 ? {} : { undrops: u }),
          ...(sourceGeneration === undefined ? {} : { sourceGeneration }),
        };
        const payload = dropPayload(request);
        const written = Effect.mapError(this.engine.write(item.projectId, "drop", payload, c.meta), whenRewound(item.id));
        return Effect.tap(Effect.map(written, (r) => r as CommittedTx), (r) =>
          Effect.sync(() => {
            committed.push(r);
            this.audit?.append({
              kind: "history.drop",
              principal: { kind: c.principal.kind, id: c.principal.id },
              outcome: "ok",
              details: { projectId: item.projectId, item: item.id, count: chunk.length, transport: c.transport },
            });
            onCommitted(r);
          }),
        );
      });
      return Effect.tapError(records, () => keepOwn);
    });
  }

  /** Verdict entries for `item` (Decision 20); never fails. */
  emit(c: Caller, item: ReviewItem, verdict: ReviewVerdictValue, txIds: ReadonlyArray<string>, counts: "accepted" | "rejected" | "none", reason?: string): void {
    const p = c.principal;
    const session = c.internal !== undefined || p.kind === "agent" || p.kind === "mcp" ? c.meta.actor.session : undefined;
    const who = c.internal !== undefined ? policyVerdict(c.internal) : { by: verdictBy(p) };
    const entries = verdictEntries({ item, verdict, ...who, txIds, counts, sessionId: session, reason, now: this.clock() });
    this.verdicts.emit(item.projectId, c.meta.actor, entries);
  }

  /**
   * Decision 13: records decisions on origins of the snapshot's change list. Newly rejected
   * origins are dropped, and rejected ones moved back undropped, in `drop` records written
   * before the decisions are; `requestChanges` hands the branch back (`changesRequested`).
   */
  decide(c: Caller, req: ReviewDecide): Effect.Effect<ReviewView, FinError> {
    return this.hold(req.itemId, this.#decide(c, req));
  }

  #decide(c: Caller, req: ReviewDecide): Effect.Effect<ReviewView, FinError> {
    const self = this;
    return Effect.gen(function* () {
      let item = yield* self.openBranchReview(req.itemId);
      yield* self.checkExpect(item, req.expect);
      const { plan } = yield* self.planner.atSnapshot(item);
      const scope = self.planner.scope(item, plan);
      const decidable = new Set(plan.entries.filter((e) => e.status !== "alreadyPresent" && scope.origins.has(e.origin)).map((e) => e.origin));
      const wanted = new Map<string, DecisionInput>();
      for (const d of req.decisions ?? []) {
        if (!decidable.has(d.txId)) {
          return yield* Effect.fail(
            finError("INVALID_REQUEST", "a decision names a transaction the review does not list", { field: "decisions", reason: "notInSnapshot", txId: d.txId }, "Decide only on the transactions the review lists."),
          );
        }
        wanted.delete(d.txId);
        wanted.set(d.txId, d);
      }
      const current = self.store.decisions(item.id);
      const all = [...wanted.values()];
      // Drops as they are now, not as the snapshot's list says (Task 7 review, rounds 1–3): a
      // rejection always writes the review's own drop record unless the origin is on the target;
      // an undrop lifts every drop of an origin, so a pending lifts it only when the newest drop
      // is the review's alone (`isReviewsOwn`); an accept lifts any, and one the review did not
      // make goes through the owner's rule (`othersDrops`: listed in `undropped`, audited).
      const standing = all.length === 0 ? undefined : yield* self.planner.standing(item);
      const status: ReadonlyMap<string, string> = standing?.status ?? new Map<string, string>();
      // A rewind may have remade a listed origin as another author's record: nothing is written.
      if (standing !== undefined) yield* self.planner.ownOrigins(item, scope, standing.plan, all.map((d) => d.txId));
      const dropped = (id: string) => status.get(id) === "dropped";
      // A separate read from the plan above: an undrop landing between them makes the origin
      // `dropUnknown`, a `REVIEW_STALE` the caller retries.
      const index = all.some((d) => dropped(d.txId)) ? yield* dropIndex(self, item) : NO_DROPS;
      const own = reviewDrops(self, item.id);
      const ours = (id: string) => isReviewsOwn(index, own, id);
      for (const d of all) if (d.decision !== "reject" && dropped(d.txId) && index.newest(d.txId) === undefined) return yield* Effect.fail(dropUnknown(item, d.txId));
      const drops = all.filter((d) => d.decision === "reject" && (status.get(d.txId) === "open" || dropped(d.txId))).map((d) => d.txId);
      const undrops = all.filter((d) => dropped(d.txId) && (d.decision === "accept" || (d.decision === "pending" && ours(d.txId)))).map((d) => d.txId);
      const undropped = all.filter((d) => d.decision === "accept" && dropped(d.txId) && !ours(d.txId)).map((d) => d.txId);
      // Which rejections found the origin open (the review's drop is its only one) and which joined another's.
      const fresh = drops.filter((id) => !dropped(id) || ours(id));
      const joined = drops.filter((id) => !fresh.includes(id));
      // Drops someone else made that these accepts cancel: only a reviewer of the target may (owner, 2026-11-12).
      const cancelled = yield* othersDrops(c, item, index, own, undropped);
      // Each cancellation is audited as the record lifting it commits: a later record refused loses none.
      const audit = (r: CommittedTx) => {
        const lifted = new Set((r.link as { undrops?: ReadonlyArray<string> } | undefined)?.undrops ?? []);
        auditCancelled(self, c, item, cancelled.filter((d) => lifted.has(d.txId)));
      };
      const written = yield* self.writeDrops(c, item, drops, undrops, standing?.plan.source.generation, audit);
      // The records the review wrote, so a later decision can tell its own drop from a newer one.
      const dropTxs = ownDropTxs(written);
      const dropDetails = { ...(fresh.length === 0 ? {} : { ownDrops: fresh }), ...(joined.length === 0 ? {} : { joinedDrops: joined }), ...(dropTxs.length === 0 ? {} : { dropTxs }) };
      const by = principalKey(c.principal);
      if (all.length > 0) yield* sync(() => self.store.setDecisions(item.id, all, by, dropDetails));
      if (req.requestChanges !== undefined) item = yield* sync(() => self.store.setState(item.id, "changesRequested", by));
      if (written.length > 0) item = yield* self.#afterOwnDrops(c, item, written);
      const batch = (v: "accept" | "reject") => all.filter((d) => d.decision === v);
      const reasonOf = (ds: ReadonlyArray<DecisionInput>) => {
        const reasons = new Set(ds.map((d) => d.reason).filter((r) => r !== undefined));
        return reasons.size === 1 ? [...reasons][0] : undefined;
      };
      const accepted = batch("accept");
      const rejected = batch("reject");
      if (accepted.length > 0) self.emit(c, item, "accepted", accepted.map((d) => d.txId), "accepted", reasonOf(accepted));
      if (rejected.length > 0) self.emit(c, item, "rejected", rejected.map((d) => d.txId), "rejected", reasonOf(rejected));
      if (req.requestChanges !== undefined) self.emit(c, item, "changesRequested", [], "none", req.requestChanges.reason);
      const view = yield* self.view(self.store.get(item.id) ?? item);
      return cancelled.length === 0 ? view : { ...view, undropped: cancelled };
    });
  }

  /**
   * After the item's own drop records: when they are the only records on the target since the
   * snapshot (they follow its head directly) and the source has not moved, the snapshot moves
   * to the target's new head, so a decision does not make its own review stale. An author's item
   * whose heads kept moving while it was planned (`REVIEW_STALE {replan}`) stays where it was:
   * the drops are written, so the decision still answers.
   */
  #afterOwnDrops(c: Caller, item: ReviewItem, written: ReadonlyArray<CommittedTx>): Effect.Effect<ReviewItem, FinError> {
    const snap = item.snapshot!;
    const direct = written.every((w, i) => w.rev === snap.targetSeq + 1 + i);
    if (!direct) return Effect.succeed(item);
    const planned = this.planner.of(planTarget(item)).pipe(
      Effect.map((plan): ReviewPlan | undefined => plan),
      Effect.catchIf((e) => e.code === "REVIEW_STALE", () => Effect.succeed(undefined)),
    );
    return Effect.flatMap(planned, (plan) => {
      if (plan === undefined) return Effect.succeed(item);
      const moved = snapshotOf(plan, this.clock());
      const own = moved.sourceSeq === snap.sourceSeq && (moved.sourceHash ?? null) === (snap.sourceHash ?? null) && moved.targetSeq === written[written.length - 1]!.rev;
      if (!own) return Effect.succeed(item);
      this.planner.remember(item, moved, plan);
      return sync(() => this.store.setSnapshot(item.id, moved, principalKey(c.principal), { reason: "ownDrop" }));
    });
  }

  /**
   * Decision 15: `rejected` drops every transaction the item would still merge into the target
   * (accepted ones too: an accepted mark on a rejected item would let a later plain merge bring
   * it in), within its scope now (#307); `dismissed` writes nothing.
   */
  close(c: Caller, req: ReviewClose): Effect.Effect<{ item: ReviewItem }, FinError> {
    return this.hold(req.itemId, this.#close(c, req));
  }

  #close(c: Caller, req: ReviewClose): Effect.Effect<{ item: ReviewItem }, FinError> {
    const self = this;
    return Effect.gen(function* () {
      const item = yield* self.item(req.itemId);
      if (!isOpen(item)) return yield* Effect.fail(reviewClosed(item));
      const by = principalKey(c.principal);
      if (item.kind !== "branchReview" || req.state === "dismissed") {
        const closed = yield* sync(() => self.store.setState(item.id, req.state, by));
        if (item.kind === "branchReview") self.emit(c, closed, "dismissed", [], "none");
        return { item: closed };
      }
      // What a merge of the item could still copy: the plan now, up to the snapshot's source seq.
      const now = yield* self.planner.now(item.projectId, item.source!, item.target!);
      const plan = restrict(now, item.snapshot?.sourceSeq ?? now.source.seq);
      const scope = self.planner.scope(item, plan);
      const origins = openOrigins(plan).filter((o) => scope.origins.has(o));
      yield* self.planner.ownOrigins(item, scope, plan, origins);
      yield* authorUnchanged(self, item);
      // Pinned to the plan the origins were chosen from (#355).
      yield* self.writeDrops(c, item, origins, [], now.source.generation);
      const closed = yield* sync(() => self.store.setState(item.id, "rejected", by));
      self.emit(c, closed, "rejected", origins, "rejected");
      return { item: closed };
    });
  }

  /** A merge's outcome, for `mergeConflict` items (`conflicts.ts`); never fails. `by` is the merger's `<kind>:<id>`. */
  observeMerge(projectId: string, from: string, into: string, outcome: MergeOutcome, by?: string): Effect.Effect<void> {
    return observeMerge(this, projectId, from, into, outcome, by);
  }

  /**
   * Session `sessionId` has ended, `branch` (an id) its root: archived when fully merged by a
   * review and no writer is live (`archive.ts`, #352); whether this call archived it.
   */
  archiveFinished(projectId: string, branch: string, sessionId: string): Effect.Effect<boolean, FinError> {
    return archiveAtLastEnd(this, projectId, branch, sessionId);
  }

  /** A branch (by id) was archived (`confirmed`: read archived after the caller's write): `conflicts.ts`; never fails. */
  observeArchived(projectId: string, branchId: string, by?: string, confirmed?: boolean): Effect.Effect<void> {
    return observeArchived(this, projectId, branchId, by, confirmed);
  }
}

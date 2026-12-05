// The reviews store (5E plan Decisions 8–10, 18): the only module that touches the `reviews`
// chain's tables. Importing it registers the chain (`server.ts` imports it before it opens the
// control store). Review text (titles, summaries, comments, reasons) is content: it is stored
// and returned, never put in an error or an audit row. An item's author is set when it opens, or
// once by `adopt` (#354), never changed after.
import {
  type CallActor,
  type StoredReviewSubject,
  type BranchPolicy,
  type Comment,
  DEFAULT_BRANCH_POLICY,
  type Decision,
  type DecisionValue,
  REVIEW_COMMENT_AT_MAX,
  REVIEW_COMMENT_MAX,
  REVIEW_COMMENTS_MAX,
  REVIEW_LIMIT,
  REVIEW_OPEN_STATES,
  REVIEW_REASON_MAX,
  REVIEW_SUMMARY_MAX,
  REVIEW_TITLE_MAX,
  type RequestedBy,
  type ReviewEvent,
  type ReviewEventKind,
  type ReviewItem,
  type ReviewKind,
  type ReviewState,
  reviewTextProblem,
  type Snapshot,
} from "@finisher/contracts";
import type { StatementSync } from "node:sqlite";
import type { ControlStore } from "../control/db.ts";
import { registerChain } from "../control/migrations.ts";
import { reviews0001 } from "../control/migrations/reviews/0001.ts";
import { reviews0002 } from "../control/migrations/reviews/0002.ts";
import { reviews0003 } from "../control/migrations/reviews/0003.ts";
import { reviews0004 } from "../control/migrations/reviews/0004.ts";
import { reviews0005 } from "../control/migrations/reviews/0005.ts";
import { ulid } from "../control/ulid.ts";
import { finError } from "../errors.ts";

// 0003's author items would be whole-branch items to a format-2 reader (#307): it must not read
// them. 0004's internal `sourceArchived` (#367) is ignored by a format-3 reader: it stays a reader.
// 0005's qualified role ids (8J Task 5) admit no session of a format-4 reader's: it fails closed.
registerChain("reviews", [reviews0001, reviews0002, reviews0003, reviews0004, reviews0005], { formatVersion: 5, minReaderVersion: 5 });

/** A new item. `snapshot` is a `branchReview`'s; `subject` a conflict list or `{pluginId}`. */
export interface NewItem {
  readonly projectId: string;
  readonly kind: ReviewKind;
  readonly source?: string;
  readonly target?: string;
  readonly snapshot?: Snapshot;
  readonly title: string;
  readonly summary?: string;
  readonly requestedBy: RequestedBy;
  readonly rederived?: boolean;
  readonly subject?: StoredReviewSubject;
  /** A `branchReview`'s author (`agent:<role>:<sessionId>`, #307); absent: the whole branch. Other kinds ignore it. */
  readonly author?: string | undefined;
}

export interface NewComment {
  readonly itemId: string;
  readonly principal: string;
  readonly actor?: CallActor;
  readonly body: string;
  readonly at?: string;
  readonly txId?: string;
}

/** A decision to record; `pending` takes the mark back. */
export interface DecisionInput {
  readonly txId: string;
  readonly decision: DecisionValue;
  readonly reason?: string | undefined;
}

export interface ItemQuery {
  readonly state?: ReviewState | undefined;
  readonly kind?: ReviewKind | undefined;
}

/** Stored rows of the other tables, as the JSON the columns hold. */
interface Row {
  id: string;
  projectId: string;
  kind: ReviewKind;
  state: ReviewState;
  source: string | null;
  target: string | null;
  snapshot: string | null;
  title: string;
  summary: string | null;
  requestedBy: string;
  createdAt: number;
  updatedAt: number;
  closedAt: number | null;
  closedBy: string | null;
  mergeId: string | null;
  rederived: number;
  subject: string | null;
  author: string | null;
}

const COLUMNS =
  "id, projectId, kind, state, source, target, snapshot, title, summary, requestedBy, createdAt, updatedAt, closedAt, closedBy, mergeId, rederived, subject, author";
const OPEN_SQL = REVIEW_OPEN_STATES.map((s) => `'${s}'`).join(", ");

const invalid = (field: string, reason: string, extra: object = {}) =>
  finError("INVALID_REQUEST", `${field} is not acceptable (${reason})`, { field, reason, ...extra }, "Shorten it or remove control characters.");

/** The text rules of Decision 10, the RPC schemas' own (`reviewTextProblem`). */
function checkText(field: string, value: string, o: { readonly min?: number; readonly max: number; readonly bytes?: boolean }): void {
  const problem = reviewTextProblem(value, o);
  if (problem !== undefined) throw invalid(field, problem, problem === "tooLong" ? { max: o.max } : {});
}

const notFound = (id: string) => finError("REVIEW_NOT_FOUND", "no such review item", { itemId: id }, "Check the item's id with a list of the project's reviews.");
const closed = (id: string, state: ReviewState) =>
  finError("REVIEW_CLOSED", `the review item is ${state}`, { itemId: id, state }, "Open a new review for the branch to decide more of it.");

const json = (v: unknown): string => JSON.stringify(v);

function itemOf(r: Row): ReviewItem {
  return {
    id: r.id,
    projectId: r.projectId,
    kind: r.kind,
    state: r.state,
    ...(r.source === null ? {} : { source: r.source }),
    ...(r.target === null ? {} : { target: r.target }),
    ...(r.snapshot === null ? {} : { snapshot: JSON.parse(r.snapshot) as Snapshot }),
    title: r.title,
    ...(r.summary === null ? {} : { summary: r.summary }),
    requestedBy: JSON.parse(r.requestedBy) as RequestedBy,
    createdAt: r.createdAt,
    updatedAt: r.updatedAt,
    ...(r.closedAt === null ? {} : { closedAt: r.closedAt }),
    ...(r.closedBy === null ? {} : { closedBy: r.closedBy }),
    ...(r.mergeId === null ? {} : { mergeId: r.mergeId }),
    rederived: r.rederived === 1,
    ...(r.subject === null ? {} : { subject: JSON.parse(r.subject) as StoredReviewSubject }),
    ...(r.author === null ? {} : { author: r.author }),
  };
}

export class ReviewStore {
  readonly #store: ControlStore;
  readonly #clock: () => number;
  readonly #onChange: ((item: ReviewItem) => void) | undefined;
  readonly #sql: Record<string, StatementSync> = {};

  /** `onChange` hears every item written (the review hub publishes it). */
  constructor(store: ControlStore, clock: () => number = Date.now, onChange?: (item: ReviewItem) => void) {
    this.#store = store;
    this.#clock = clock;
    this.#onChange = onChange;
  }

  #stmt(sql: string): StatementSync {
    return (this.#sql[sql] ??= this.#store.db.prepare(sql));
  }

  #changed(id: string): ReviewItem {
    const item = this.get(id) as ReviewItem;
    this.#onChange?.(item);
    return item;
  }

  #event(itemId: string, kind: ReviewEventKind, by: string, details: object = {}): void {
    this.#stmt("INSERT INTO review_events (itemId, at, kind, by, details) VALUES (?, ?, ?, ?, ?)").run(itemId, this.#clock(), kind, by, json(details));
  }

  get(id: string): ReviewItem | undefined {
    const r = this.#stmt(`SELECT ${COLUMNS} FROM reviews WHERE id = ?`).get(id) as Row | undefined;
    return r === undefined ? undefined : itemOf(r);
  }

  /**
   * The open `branchReview` or `mergeConflict` of a pair and `author` (absent: the author-less,
   * whole-branch one), if any: an open one is unique per pair and author (reviews 0003).
   */
  findOpen(projectId: string, kind: ReviewKind, source: string, target: string, author?: string): ReviewItem | undefined {
    const r = this.#stmt(
      `SELECT ${COLUMNS} FROM reviews WHERE projectId = ? AND kind = ? AND source = ? AND target = ? AND COALESCE(author, '') = ? AND state IN (${OPEN_SQL})`,
    ).get(projectId, kind, source, target, author ?? "") as Row | undefined;
    return r === undefined ? undefined : itemOf(r);
  }

  /** Every open item of `kind` across projects (a plugin install supersedes its suggestions). */
  openOfKind(kind: ReviewKind): ReadonlyArray<ReviewItem> {
    const rows = this.#stmt(`SELECT ${COLUMNS} FROM reviews WHERE kind = ? AND state IN (${OPEN_SQL}) ORDER BY createdAt, id`).all(kind) as unknown as Row[];
    return rows.map(itemOf);
  }

  /** Newest first. */
  list(projectId: string, q: ItemQuery = {}): ReadonlyArray<ReviewItem> {
    const where = ["projectId = ?"];
    const args: string[] = [projectId];
    if (q.state !== undefined) (where.push("state = ?"), args.push(q.state));
    if (q.kind !== undefined) (where.push("kind = ?"), args.push(q.kind));
    const rows = this.#store.db.prepare(`SELECT ${COLUMNS} FROM reviews WHERE ${where.join(" AND ")} ORDER BY createdAt DESC, id DESC`).all(...args) as unknown as Row[];
    return rows.map(itemOf);
  }

  /** Items still open (`open` or `changesRequested`) in a project: what `REVIEW_LIMIT` counts (suggestions have their own cap). */
  openCount(projectId: string): number {
    const r = this.#stmt(`SELECT COUNT(*) AS n FROM reviews WHERE projectId = ? AND kind != 'pluginSuggestion' AND state IN (${OPEN_SQL})`).get(projectId) as { n: number };
    return r.n;
  }

  /**
   * Opens an item. A second open `branchReview` or `mergeConflict` for the same pair (and, for a
   * `branchReview`, the same `author`) answers the open one unchanged (Decision 10; `findOpen`
   * first when the caller must tell). At most
   * `REVIEW_LIMIT` open items per project (`REVIEW_LIMIT`, exit 4).
   */
  open(item: NewItem): ReviewItem {
    checkText("title", item.title, { min: 1, max: REVIEW_TITLE_MAX });
    if (item.summary !== undefined) checkText("summary", item.summary, { max: REVIEW_SUMMARY_MAX, bytes: true });
    const author = item.kind === "branchReview" ? item.author : undefined;
    return this.#store.tx(() => {
      if (item.source !== undefined && item.target !== undefined && item.kind !== "pluginSuggestion") {
        const existing = this.findOpen(item.projectId, item.kind, item.source, item.target, author);
        if (existing !== undefined) return existing;
      }
      if (item.kind !== "pluginSuggestion" && this.openCount(item.projectId) >= REVIEW_LIMIT) {
        throw finError(
          "REVIEW_LIMIT",
          `the project already has ${REVIEW_LIMIT} open review items`,
          { projectId: item.projectId, max: REVIEW_LIMIT },
          "Close or merge some of the open reviews first.",
        );
      }
      const now = this.#clock();
      const id = ulid(now);
      this.#stmt(
        `INSERT INTO reviews (${COLUMNS}) VALUES (?, ?, ?, 'open', ?, ?, ?, ?, ?, ?, ?, ?, NULL, NULL, NULL, ?, ?, ?)`,
      ).run(
        id,
        item.projectId,
        item.kind,
        item.source ?? null,
        item.target ?? null,
        item.snapshot === undefined ? null : json(item.snapshot),
        item.title,
        item.summary ?? null,
        json(item.requestedBy),
        now,
        now,
        item.rederived === true ? 1 : 0,
        item.subject === undefined ? null : json(item.subject),
        author ?? null,
      );
      this.#event(id, "opened", item.requestedBy.principal, item.rederived === true ? { rederived: true } : {});
      return this.#changed(id);
    });
  }

  /** The item, open for writing: unknown is `REVIEW_NOT_FOUND`, a closed one `REVIEW_CLOSED`. */
  #writable(id: string): ReviewItem {
    const item = this.get(id);
    if (item === undefined) throw notFound(id);
    if (!REVIEW_OPEN_STATES.includes(item.state)) throw closed(id, item.state);
    return item;
  }

  /** Decisions by origin txId. They outlive refreshes of the snapshot. */
  decisions(id: string): ReadonlyMap<string, Decision> {
    const rows = this.#stmt("SELECT txId, decision, decidedBy, reason, at FROM review_decisions WHERE itemId = ? ORDER BY txId").all(id) as unknown as Array<{
      txId: string;
      decision: "accept" | "reject";
      decidedBy: string;
      reason: string | null;
      at: number;
    }>;
    return new Map(rows.map((r) => [r.txId, { txId: r.txId, decision: r.decision, decidedBy: r.decidedBy, ...(r.reason === null ? {} : { reason: r.reason }), decidedAt: r.at }]));
  }

  /** Records decisions in one transaction; `pending` deletes the mark. Later entries win. `details` join the event (ids and counts only). */
  setDecisions(id: string, ds: ReadonlyArray<DecisionInput>, by: string, details: object = {}): void {
    for (const d of ds) if (d.reason !== undefined) checkText("reason", d.reason, { max: REVIEW_REASON_MAX, bytes: true });
    this.#store.tx(() => {
      this.#writable(id);
      const now = this.#clock();
      let accepted = 0;
      let rejected = 0;
      for (const d of ds) {
        if (d.decision === "pending") {
          this.#stmt("DELETE FROM review_decisions WHERE itemId = ? AND txId = ?").run(id, d.txId);
          continue;
        }
        this.#stmt(
          "INSERT INTO review_decisions (itemId, txId, decision, decidedBy, reason, at) VALUES (?, ?, ?, ?, ?, ?) " +
            "ON CONFLICT (itemId, txId) DO UPDATE SET decision = excluded.decision, decidedBy = excluded.decidedBy, reason = excluded.reason, at = excluded.at",
        ).run(id, d.txId, d.decision, by, d.reason ?? null, now);
        if (d.decision === "accept") accepted++;
        else rejected++;
      }
      this.#stmt("UPDATE reviews SET updatedAt = ? WHERE id = ?").run(now, id);
      this.#event(id, "decided", by, { accepted, rejected, pending: ds.length - accepted - rejected, ...details });
    });
    this.#changed(id);
  }

  /**
   * Moves an item to `state` (an open one to any state; `open` ↔ `changesRequested`; a closed
   * one is `REVIEW_CLOSED`). `extra.snapshot` replaces the snapshot (a refresh); `extra.mergeId`
   * records a merge; `extra.dropTxs`, the drop records a rejection wrote, joins a terminal
   * state's event (#375), so `reviewDrops` counts them as the review's own. A terminal state
   * stamps `closedAt` and `closedBy`.
   */
  setState(id: string, state: ReviewState, by: string, extra: { readonly mergeId?: string; readonly snapshot?: Snapshot; readonly dropTxs?: ReadonlyArray<string> } = {}): ReviewItem {
    this.#store.tx(() => {
      const item = this.#writable(id);
      const now = this.#clock();
      const terminal = !REVIEW_OPEN_STATES.includes(state);
      this.#stmt(
        "UPDATE reviews SET state = ?, updatedAt = ?, closedAt = ?, closedBy = ?, mergeId = COALESCE(?, mergeId), snapshot = COALESCE(?, snapshot) WHERE id = ?",
      ).run(state, now, terminal ? now : null, terminal ? by : null, extra.mergeId ?? null, extra.snapshot === undefined ? null : json(extra.snapshot), id);
      const kind: ReviewEventKind =
        state === "merged" ? "merged" : state === "changesRequested" ? "changesRequested" : state === "superseded" ? "superseded" : terminal ? "closed" : item.state === "changesRequested" ? "reopened" : "refreshed";
      const own = extra.dropTxs === undefined || extra.dropTxs.length === 0 ? {} : { dropTxs: [...extra.dropTxs] };
      this.#event(id, kind, by, terminal ? { state, ...own } : {});
    });
    return this.#changed(id);
  }

  /** Moves the snapshot (a refresh) without changing the state; `details` go into the event (ids and words only). */
  setSnapshot(id: string, snapshot: Snapshot, by: string, details: object = {}): ReviewItem {
    this.#store.tx(() => {
      this.#writable(id);
      this.#stmt("UPDATE reviews SET snapshot = ?, updatedAt = ? WHERE id = ?").run(json(snapshot), this.#clock(), id);
      this.#event(id, "refreshed", by, details);
    });
    return this.#changed(id);
  }

  /**
   * Makes an open author-less `branchReview` `author`'s at `snapshot`, planned for that author
   * (#354: a session's request of its own root made before reviews 0003). One transaction
   * re-checks that the pair has no open item of `author` (else it answers that one, unchanged)
   * and that the item is open, author-less and was requested by `by`; sets the author and the
   * snapshot, reopens a `changesRequested` item (its requester asks), and answers it, else
   * undefined. Recorded `refreshed {reason: adopted}` (after `reopened`, when it reopens).
   */
  adopt(id: string, author: string, by: string, snapshot: Snapshot): ReviewItem | undefined {
    const found = this.#store.tx((): ReviewItem | "adopted" | undefined => {
      const item = this.get(id);
      if (item?.kind !== "branchReview" || item.source === undefined || item.target === undefined) return undefined;
      const theirs = this.findOpen(item.projectId, "branchReview", item.source, item.target, author);
      if (theirs !== undefined) return theirs;
      if (!REVIEW_OPEN_STATES.includes(item.state) || item.author !== undefined || item.requestedBy.principal !== by) return undefined;
      this.#stmt("UPDATE reviews SET author = ?, snapshot = ?, state = 'open', updatedAt = ? WHERE id = ?").run(author, json(snapshot), this.#clock(), id);
      if (item.state === "changesRequested") this.#event(id, "reopened", by);
      this.#event(id, "refreshed", by, { reason: "adopted" });
      return "adopted";
    });
    return found === "adopted" ? this.#changed(id) : found;
  }

  /**
   * The source was archived (#367, reviews 0004): its `merged` `branchReview` items (or only
   * `itemId`) are marked `sourceArchived`, internal (no event, not published, `updatedAt` unchanged).
   */
  markSourceArchived(projectId: string, source: string, itemId?: string): void {
    const sql = "UPDATE reviews SET sourceArchived = 1 WHERE projectId = ? AND kind = 'branchReview' AND source = ? AND state = 'merged'";
    if (itemId === undefined) this.#stmt(sql).run(projectId, source);
    else this.#stmt(`${sql} AND id = ?`).run(projectId, source, itemId);
  }

  /** Whether the item is marked `sourceArchived` (`markSourceArchived`); false for an unknown one. */
  sourceArchived(id: string): boolean {
    return (this.#stmt("SELECT sourceArchived FROM reviews WHERE id = ?").get(id) as { sourceArchived: number } | undefined)?.sourceArchived === 1;
  }

  /** Replaces an open item's `subject` (a `mergeConflict`'s conflict list) and touches it. */
  setSubject(id: string, subject: StoredReviewSubject): ReviewItem {
    this.#store.tx(() => {
      this.#writable(id);
      this.#stmt("UPDATE reviews SET subject = ?, updatedAt = ? WHERE id = ?").run(json(subject), this.#clock(), id);
    });
    return this.#changed(id);
  }

  comment(c: NewComment): Comment {
    checkText("body", c.body, { min: 1, max: REVIEW_COMMENT_MAX, bytes: true });
    if (c.at !== undefined) checkText("at", c.at, { max: REVIEW_COMMENT_AT_MAX });
    const comment = this.#store.tx(() => {
      this.#writable(c.itemId);
      const n = (this.#stmt("SELECT COUNT(*) AS n FROM review_comments WHERE itemId = ?").get(c.itemId) as { n: number }).n;
      if (n >= REVIEW_COMMENTS_MAX) {
        throw finError("REVIEW_LIMIT", `the item already has ${REVIEW_COMMENTS_MAX} comments`, { itemId: c.itemId, max: REVIEW_COMMENTS_MAX, reason: "comments" });
      }
      const now = this.#clock();
      const made: Comment = {
        id: ulid(now),
        itemId: c.itemId,
        principal: c.principal,
        ...(c.actor === undefined ? {} : { actor: c.actor }),
        body: c.body,
        ...(c.at === undefined ? {} : { at: c.at }),
        ...(c.txId === undefined ? {} : { txId: c.txId }),
        createdAt: now,
      };
      this.#stmt("INSERT INTO review_comments (id, itemId, principal, actor, body, at, txId, createdAt) VALUES (?, ?, ?, ?, ?, ?, ?, ?)").run(
        made.id,
        made.itemId,
        made.principal,
        c.actor === undefined ? null : json(c.actor),
        made.body,
        c.at ?? null,
        c.txId ?? null,
        now,
      );
      this.#stmt("UPDATE reviews SET updatedAt = ? WHERE id = ?").run(now, c.itemId);
      return made;
    });
    this.#changed(c.itemId);
    return comment;
  }

  comments(id: string): ReadonlyArray<Comment> {
    const rows = this.#stmt("SELECT id, itemId, principal, actor, body, at, txId, createdAt FROM review_comments WHERE itemId = ? ORDER BY createdAt, id").all(id) as unknown as Array<{
      id: string;
      itemId: string;
      principal: string;
      actor: string | null;
      body: string;
      at: string | null;
      txId: string | null;
      createdAt: number;
    }>;
    return rows.map((r) => ({
      id: r.id,
      itemId: r.itemId,
      principal: r.principal,
      ...(r.actor === null ? {} : { actor: JSON.parse(r.actor) as CallActor }),
      body: r.body,
      ...(r.at === null ? {} : { at: r.at }),
      ...(r.txId === null ? {} : { txId: r.txId }),
      createdAt: r.createdAt,
    }));
  }

  events(id: string): ReadonlyArray<ReviewEvent> {
    const rows = this.#stmt("SELECT id, itemId, at, kind, by, details FROM review_events WHERE itemId = ? ORDER BY id").all(id) as unknown as Array<{
      id: number;
      itemId: string;
      at: number;
      kind: ReviewEventKind;
      by: string;
      details: string;
    }>;
    return rows.map((r) => ({ ...r, details: JSON.parse(r.details) as Record<string, unknown> }));
  }

  /** The project's policy; the default (`main` protected, nothing else on) when none was set. */
  policy(projectId: string): BranchPolicy {
    const r = this.#policyRow(projectId);
    if (r === undefined) return DEFAULT_BRANCH_POLICY;
    const autoMerge = JSON.parse(r.autoMerge) as StoredAutoMerge;
    return {
      protected: JSON.parse(r.protected) as string[],
      requireReview: r.requireReview === 1,
      autoMerge: {
        enabled: autoMerge.enabled,
        ...(autoMerge.roles === undefined ? {} : { roles: autoMerge.roles }),
        ...(autoMerge.critics === undefined ? {} : { critics: autoMerge.critics }),
        ...(autoMerge.into === undefined ? {} : { into: autoMerge.into }),
      },
    };
  }

  /** Who turned the project's auto merge on (`<kind>:<id>`), while it is on (Decision 19). */
  autoMergeEnabledBy(projectId: string): string | undefined {
    const r = this.#policyRow(projectId);
    if (r === undefined) return undefined;
    const autoMerge = JSON.parse(r.autoMerge) as StoredAutoMerge;
    return autoMerge.enabled ? autoMerge.enabledBy : undefined;
  }

  #policyRow(projectId: string) {
    return this.#stmt("SELECT protected, requireReview, autoMerge FROM branch_policy WHERE projectId = ?").get(projectId) as
      | { protected: string; requireReview: number; autoMerge: string }
      | undefined;
  }

  /**
   * Stores the policy and answers the one it replaced (the default when none was set). With
   * auto merge on, `enabledBy` names who turned it on (kept from the stored policy when not
   * given); with it off, nobody is kept.
   */
  setPolicy(projectId: string, p: BranchPolicy, enabledBy?: string): { readonly old: BranchPolicy } {
    return this.#store.tx(() => {
      const old = this.policy(projectId);
      const by = p.autoMerge.enabled ? (enabledBy ?? this.autoMergeEnabledBy(projectId)) : undefined;
      const roles = p.autoMerge.roles === undefined ? undefined : [...new Set(p.autoMerge.roles)];
      const into = p.autoMerge.into;
      const critics = p.autoMerge.critics;
      const autoMerge: StoredAutoMerge = {
        enabled: p.autoMerge.enabled,
        ...(roles === undefined ? {} : { roles }),
        ...(critics === undefined ? {} : { critics: critics.map((c) => ({ id: c.id, sha256: c.sha256 })) }),
        ...(into === undefined ? {} : { into }),
        ...(by === undefined ? {} : { enabledBy: by }),
      };
      this.#stmt(
        "INSERT INTO branch_policy (projectId, protected, requireReview, autoMerge) VALUES (?, ?, ?, ?) " +
          "ON CONFLICT (projectId) DO UPDATE SET protected = excluded.protected, requireReview = excluded.requireReview, autoMerge = excluded.autoMerge",
      ).run(projectId, json([...new Set(p.protected)]), p.requireReview ? 1 : 0, json(autoMerge));
      return { old };
    });
  }

  /**
   * The QA-gate and critic verdicts recorded on an item (`review_verdicts`, reserved for
   * sub-project 10; 5E writes it only in tests), oldest first, each with the snapshot it judged
   * and, since reviews 0002, the session that judged it (a critic's: 7B Task 12).
   */
  verdicts(itemId: string): ReadonlyArray<StoredVerdict> {
    const rows = this.#stmt("SELECT verdictId, kind, snapshot, pass, at, session FROM review_verdicts WHERE itemId = ? ORDER BY at, verdictId").all(itemId) as Array<{
      verdictId: string;
      kind: "qa" | "critic";
      snapshot: string;
      pass: number;
      at: number;
      session: string | null;
    }>;
    return rows.map((r) => ({
      verdictId: r.verdictId,
      kind: r.kind,
      snapshot: JSON.parse(r.snapshot) as Snapshot,
      pass: r.pass === 1,
      at: r.at,
      ...(r.session === null ? {} : { session: r.session }),
    }));
  }
}

/**
 * `branch_policy.autoMerge` as stored: the switch, the roles it admits (qualified ids since reviews
 * 0005; absent: all), the recorded critics (8J Task 5; absent: none), its target (absent: `main`)
 * and who turned it on.
 */
interface StoredAutoMerge {
  readonly enabled: boolean;
  readonly roles?: ReadonlyArray<string>;
  readonly critics?: ReadonlyArray<{ readonly id: string; readonly sha256: string }>;
  /** The branch id it merges into; absent: `main`. */
  readonly into?: string;
  readonly enabledBy?: string;
}

/** A `review_verdicts` row. */
export interface StoredVerdict {
  readonly verdictId: string;
  readonly kind: "qa" | "critic";
  readonly snapshot: Snapshot;
  readonly pass: boolean;
  readonly at: number;
  /** The session that judged it (a critic's verdict names its critic session). */
  readonly session?: string;
}

// Review items (5E plan Decisions 8–10, spec §8.1): TS-owned Effect Schemas, since the items
// live in `control.db` and no Rust type models them. The change list of a `branchReview` is the
// generated `ReviewPlan` (fin-core), derived at the item's snapshot and never stored.
import { Schema, SchemaTransformation } from "effect";
import { stored } from "./generated/schemas.ts";

/** Open `branchReview`/`mergeConflict`/`pluginSuggestion` items one project may hold (Decision 10; `REVIEW_LIMIT`). */
export const REVIEW_LIMIT = 256;
/** A title is 1–200 characters. */
export const REVIEW_TITLE_MAX = 200;
/** A summary is at most 8 KiB. */
export const REVIEW_SUMMARY_MAX = 8 * 1024;
/** A comment is at most 16 KiB. */
export const REVIEW_COMMENT_MAX = 16 * 1024;
/** Comments one item holds. */
export const REVIEW_COMMENTS_MAX = 1000;
/** A decision's reason is at most 2 KiB. */
export const REVIEW_REASON_MAX = 2 * 1024;
/** Decisions in one `review.decide`. */
export const REVIEW_DECISIONS_MAX = 10_000;
/** Protected branches one project's policy names. */
export const REVIEW_PROTECTED_MAX = 64;
/** A comment's `at` (a timeline position as the client wrote it) is at most this many characters. */
export const REVIEW_COMMENT_AT_MAX = 64;

/** Control characters review text may not hold: C0 but newline, DEL and C1 (Decision 10). */
export const REVIEW_CONTROL = /[\u0000-\u0009\u000b-\u001f\u007f-\u009f]/;

/**
 * What is wrong with review text, or `undefined`: the one rule both the RPC schemas and the
 * reviews store apply. A title's length is in code points, every other text's in UTF-8 bytes
 * (Decision 10: summaries 8 KiB, comments 16 KiB, reasons 2 KiB).
 */
export function reviewTextProblem(value: string, o: { readonly min?: number; readonly max: number; readonly bytes?: boolean }): "empty" | "tooLong" | "control" | undefined {
  const n = o.bytes === true ? new TextEncoder().encode(value).length : [...value].length;
  if (n < (o.min ?? 0)) return "empty";
  if (n > o.max) return "tooLong";
  return REVIEW_CONTROL.test(value) ? "control" : undefined;
}

/** `qaFinding` and `criticSummary` join with sub-project 10 (spec §8.1). */
export const REVIEW_KINDS = ["branchReview", "mergeConflict", "pluginSuggestion"] as const;
export const ReviewKindSchema = Schema.Literals(REVIEW_KINDS);
export type ReviewKind = typeof ReviewKindSchema.Type;

/** `open` ↔ `changesRequested` → `merged` | `rejected` | `dismissed` | `superseded`. */
export const REVIEW_STATES = ["open", "changesRequested", "merged", "rejected", "dismissed", "superseded"] as const;
export const ReviewStateSchema = Schema.Literals(REVIEW_STATES);
export type ReviewState = typeof ReviewStateSchema.Type;
/** The states an item can still be decided in. */
export const REVIEW_OPEN_STATES: ReadonlyArray<ReviewState> = ["open", "changesRequested"];

export const DecisionValueSchema = Schema.Literals(["accept", "reject", "pending"]);
export type DecisionValue = typeof DecisionValueSchema.Type;

/**
 * The heads a change list was planned at (Decision 9): `expect` must match the seqs and hashes
 * (`plannedAt` is ignored), so a rewind to the same seq is caught. A hash is absent at the start
 * of a branch.
 */
export const SnapshotSchema = Schema.Struct({
  sourceSeq: Schema.Number,
  sourceHash: Schema.optional(Schema.String),
  targetSeq: Schema.Number,
  targetHash: Schema.optional(Schema.String),
  plannedAt: Schema.Number,
});
export type Snapshot = typeof SnapshotSchema.Type;

/**
 * The actor a call carried (finisherd's `actorFor`, spec §3.4): fin-core's `Actor` kinds, its
 * ids as the call gave them (a `local` caller's headers are not checked as ids).
 */
export const CallActorSchema = Schema.Struct({ kind: Schema.String, session: Schema.optionalKey(Schema.String), call: Schema.optionalKey(Schema.String) });
export type CallActor = typeof CallActorSchema.Type;

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);

/**
 * A review item's `subject` as `control.db` stores it: a `mergeConflict`'s conflicts or a
 * `pluginSuggestion`'s plugin; one a project file recommended keeps the `customiseHash` it was
 * recorded under (8I Task 11a; stored only, never on the wire).
 */
export type StoredReviewSubject = { readonly conflicts: ReadonlyArray<unknown> } | { readonly pluginId: string; readonly customiseHash?: string };

const ReviewSubjectWire = Schema.Union([
  /** A `mergeConflict`'s conflicts (fin-core's `Conflict`s the merge reported, at most 200). */
  Schema.Struct({ kind: Schema.Literal("conflicts"), conflicts: Schema.Array(stored<unknown>("Conflict")) }),
  /** A `pluginSuggestion`'s plugin. */
  Schema.Struct({ kind: Schema.Literal("plugin"), pluginId: Schema.String }),
]);
type ReviewSubjectWire = typeof ReviewSubjectWire.Type;

const subjectToWire = (s: StoredReviewSubject): ReviewSubjectWire => ("pluginId" in s ? { kind: "plugin", pluginId: s.pluginId } : { kind: "conflicts", conflicts: s.conflicts });
const subjectFromWire = (w: ReviewSubjectWire): StoredReviewSubject => (w.kind === "plugin" ? { pluginId: w.pluginId } : { conflicts: w.conflicts }); // kind-check: the review subject's wire tag, not a principal kind

/**
 * A review item's `subject`: stored as it was written (`{conflicts}` or `{pluginId}`; stored
 * shapes never change), a union tagged by `kind` (`conflicts` | `plugin`) on the wire (#571).
 */
export const ReviewSubjectSchema = ReviewSubjectWire.pipe(
  Schema.decodeTo(
    Schema.declare((u: unknown): u is StoredReviewSubject => isObj(u) && (Array.isArray(u.conflicts) || typeof u.pluginId === "string")),
    SchemaTransformation.transform({ decode: subjectFromWire, encode: subjectToWire }),
  ),
);

/**
 * Who asked: the principal (`kind:id`; `principalId` on the wire, #571: `principal` is a
 * principal's object) and the actor the call carried (`actorFor`).
 */
export const RequestedBySchema = Schema.Struct({ principal: Schema.String, actor: Schema.optional(CallActorSchema) }).pipe(Schema.encodeKeys({ principal: "principalId" }));
export type RequestedBy = typeof RequestedBySchema.Type;

/** One review item. `source`/`target` are branch ids; `subject` is a conflict list or `{pluginId}`. */
export const ReviewItemSchema = Schema.Struct({
  id: Schema.String,
  projectId: Schema.String,
  kind: ReviewKindSchema,
  state: ReviewStateSchema,
  source: Schema.optional(Schema.String),
  target: Schema.optional(Schema.String),
  snapshot: Schema.optional(SnapshotSchema),
  title: Schema.String,
  summary: Schema.optional(Schema.String),
  requestedBy: RequestedBySchema,
  createdAt: Schema.Number,
  updatedAt: Schema.Number,
  closedAt: Schema.optional(Schema.Number),
  closedBy: Schema.optional(Schema.String),
  mergeId: Schema.optional(Schema.String),
  /** Made by the server after a move or a reset, not requested (Decision 22). */
  rederived: Schema.Boolean,
  subject: Schema.optional(ReviewSubjectSchema),
  /**
   * A `branchReview` that is one writer's review of a branch several sessions write (arch D42,
   * #307): the record author `agent:<role>:<sessionId>` whose records it covers. Absent: the
   * whole branch (a person's request, a re-derived item, every item before reviews 0003).
   */
  author: Schema.optional(Schema.String),
});
export type ReviewItem = typeof ReviewItemSchema.Type;

/** A decision on one origin transaction; keyed `(itemId, txId)`, so it survives a refresh. */
export const DecisionSchema = Schema.Struct({
  txId: Schema.String,
  decision: Schema.Literals(["accept", "reject"]),
  decidedBy: Schema.String,
  reason: Schema.optional(Schema.String),
  decidedAt: Schema.Number,
});
export type Decision = typeof DecisionSchema.Type;

/** A comment; its principal (`kind:id`) is `principalId` on the wire (#571). */
export const CommentSchema = Schema.Struct({
  id: Schema.String,
  itemId: Schema.String,
  principal: Schema.String,
  actor: Schema.optional(CallActorSchema),
  body: Schema.String,
  /** A rational time on the timeline, as the ops write it. */
  at: Schema.optional(Schema.String),
  txId: Schema.optional(Schema.String),
  createdAt: Schema.Number,
}).pipe(Schema.encodeKeys({ principal: "principalId" }));
export type Comment = typeof CommentSchema.Type;

/** What `review_events` records. */
export const REVIEW_EVENT_KINDS = ["opened", "refreshed", "decided", "changesRequested", "merged", "closed", "superseded", "reopened"] as const;
export const ReviewEventKindSchema = Schema.Literals(REVIEW_EVENT_KINDS);
export type ReviewEventKind = typeof ReviewEventKindSchema.Type;

export const ReviewEventSchema = Schema.Struct({
  id: Schema.Number,
  itemId: Schema.String,
  at: Schema.Number,
  kind: ReviewEventKindSchema,
  by: Schema.String,
  details: Schema.Record(Schema.String, Schema.Unknown),
});
export type ReviewEvent = typeof ReviewEventSchema.Type;

/** At most this many roles in `autoMerge.roles`. */
export const REVIEW_AUTO_MERGE_ROLES_MAX = 32;
/**
 * A role's qualified id, `@publisher/name:<local>` (plugins-first-class §4.4), or a bare local
 * name (`roles/*.json` `name`; what a policy held before 8J Task 5, reviews 0005).
 */
export const ROLE_ID_PATTERN = /^(@[a-z0-9][a-z0-9-]{0,63}\/[a-z0-9][a-z0-9-]{0,63}:)?[a-z][a-z0-9]*(-[a-z0-9]+)*$/;
const RoleNameSchema = Schema.String.check(Schema.isPattern(ROLE_ID_PATTERN), Schema.isMaxLength(200));
/** At most this many recorded critics. */
export const REVIEW_AUTO_MERGE_CRITICS_MAX = 8;
/** A critic the person recorded (plugins-first-class §3.2): the role's qualified id and content hash. */
export const RecordedCriticSchema = Schema.Struct({
  id: RoleNameSchema,
  sha256: Schema.String.check(Schema.isPattern(/^[0-9a-f]{64}$/)),
});
export type RecordedCritic = typeof RecordedCriticSchema.Type;
/**
 * `branch_policy.autoMerge` (sp7 §6.5): the switch, the roles whose `auto` sessions it admits
 * (qualified ids; absent: every role), the critics whose verdicts the gate accepts (8J Task 5:
 * each a role declaring `critic: true`, pinned by hash; absent or empty: none) and the one branch
 * it merges into (`into`: a reference in `review.policy`, stored as the branch's id; absent: the
 * project's `main`).
 */
export const AutoMergePolicySchema = Schema.Struct({
  enabled: Schema.Boolean,
  roles: Schema.optional(Schema.Array(RoleNameSchema).check(Schema.isMaxLength(REVIEW_AUTO_MERGE_ROLES_MAX))),
  critics: Schema.optional(Schema.Array(RecordedCriticSchema).check(Schema.isMaxLength(REVIEW_AUTO_MERGE_CRITICS_MAX))),
  into: Schema.optional(Schema.String.check(Schema.isMinLength(1), Schema.isMaxLength(256))),
});
/** The branch auto merge merges into when the policy names none: the project's main branch (its id). */
export const AUTO_MERGE_DEFAULT_INTO = "main";

/** The per-project policy (Decision 18); the default protects `main` and turns the rest off. */
export const BranchPolicySchema = Schema.Struct({
  /** Branch ids. */
  protected: Schema.Array(Schema.String),
  requireReview: Schema.Boolean,
  autoMerge: AutoMergePolicySchema,
});
export type BranchPolicy = typeof BranchPolicySchema.Type;
export const DEFAULT_BRANCH_POLICY: BranchPolicy = { protected: ["main"], requireReview: false, autoMerge: { enabled: false } };

/** What `review.watch` carries: the project's items first, then each change. Never a re-plan. */
/** On the wire the reviews are `reviews` and `review` (#571: `items` and `item` name model items). */
export const ReviewWatchEventSchema = Schema.Union([
  Schema.Struct({ type: Schema.Literal("snapshot"), items: Schema.Array(ReviewItemSchema) }).pipe(Schema.encodeKeys({ items: "reviews" })),
  Schema.Struct({ type: Schema.Literal("item"), item: ReviewItemSchema }).pipe(Schema.encodeKeys({ item: "review" })),
]);
export type ReviewWatchEvent = typeof ReviewWatchEventSchema.Type;
/** Events a `review.watch` holds for a reader that falls behind; past it the stream ends `WATCH_LAGGING`. */
export const REVIEW_WATCH_BUFFER = 256;

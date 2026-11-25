// The payloads and answers of the `review.*` RPCs (5E plan Decision 23, spec §8.6); the RPCs, their
// rules and streams are the review feature module's (`rpc/review.ts`, #230). Review text (titles,
// summaries, comments, reasons) is content: never audited, never in an error.
import type { ReviewPlan } from "@finisher/core-types";
import { Schema } from "effect";
import { ChallengeField } from "./auth.ts";
import { anyObject } from "./agent-nodes.ts";
import { MergeReportSchema } from "./generated/schemas.ts";
import {
  AutoMergePolicySchema,
  BranchPolicySchema,
  CommentSchema,
  DecisionSchema,
  DecisionValueSchema,
  REVIEW_COMMENT_MAX,
  REVIEW_COMMENT_AT_MAX,
  REVIEW_DECISIONS_MAX,
  REVIEW_PROTECTED_MAX,
  REVIEW_REASON_MAX,
  REVIEW_SUMMARY_MAX,
  REVIEW_TITLE_MAX,
  ReviewItemSchema,
  ReviewKindSchema,
  ReviewStateSchema,
  reviewTextProblem,
  SnapshotSchema,
} from "./reviews.ts";

/** Review text under the store's own rule (`reviewTextProblem`: code points for titles, UTF-8 bytes otherwise). */
const reviewText = (o: { readonly min?: number; readonly max: number; readonly bytes?: boolean }) =>
  Schema.String.check(Schema.makeFilter((s: string) => reviewTextProblem(s, o) === undefined, { expected: `review text (${o.bytes === true ? "bytes" : "characters"} ≤ ${o.max}, no control characters but newlines)` }));
const text = (max: number) => reviewText({ max, bytes: true });
const Title = reviewText({ min: 1, max: REVIEW_TITLE_MAX });
const TxId = Schema.String.check(Schema.isMinLength(1), Schema.isMaxLength(256));

export const ReviewIdPayload = Schema.Struct({ itemId: Schema.String });

/** `into` defaults to `main`. A second open request for the same pair answers the open item (`existing`). */
export const ReviewRequestPayload = Schema.Struct({
  projectId: Schema.String,
  source: Schema.String,
  into: Schema.optional(Schema.String),
  title: Title,
  summary: Schema.optional(text(REVIEW_SUMMARY_MAX)),
});
/** On the wire the item is `review` (#571: `item` is a timeline item's id), as in every review answer. */
export const ReviewRequestSuccess = Schema.Struct({ item: ReviewItemSchema, existing: Schema.Boolean }).pipe(Schema.encodeKeys({ item: "review" }));

export const ReviewCommentPayload = Schema.Struct({
  itemId: Schema.String,
  body: reviewText({ min: 1, max: REVIEW_COMMENT_MAX, bytes: true }),
  at: Schema.optional(reviewText({ max: REVIEW_COMMENT_AT_MAX })),
  txId: Schema.optional(TxId),
});
export const ReviewCommentSuccess = Schema.Struct({ comment: CommentSchema });

/**
 * An item with its change list (`plan`, the generated `ReviewPlan` at the item's snapshot), the
 * decisions made so far (keyed by origin txId) and `stale`: either head moved since.
 */
export const ReviewViewSchema = Schema.Struct({
  item: ReviewItemSchema,
  stale: Schema.Boolean,
  plan: Schema.optional(anyObject),
  decisions: Schema.Array(DecisionSchema),
  comments: Schema.Array(CommentSchema),
  /**
   * `review.decide` only: the drops another principal made that its accepts cancelled (owner
   * decision 2026-11-12, a reviewer of the target only): the origin, the drop record, its author.
   */
  undropped: Schema.optional(Schema.Array(Schema.Struct({ txId: Schema.String, dropTx: Schema.String, droppedBy: Schema.String }))),
}).pipe(Schema.encodeKeys({ item: "review" }));
export type ReviewView = Omit<typeof ReviewViewSchema.Type, "plan"> & { readonly plan?: ReviewPlan };

export const ReviewListPayload = Schema.Struct({
  projectId: Schema.String,
  state: Schema.optional(ReviewStateSchema),
  kind: Schema.optional(ReviewKindSchema),
});
export const ReviewListSuccess = Schema.Struct({ items: Schema.Array(ReviewItemSchema) }).pipe(Schema.encodeKeys({ items: "reviews" }));

export const ReviewWatchPayload = Schema.Struct({ projectId: Schema.String });

/** A decision to record: `pending` takes a mark back. */
export const ReviewDecisionInput = Schema.Struct({
  txId: TxId,
  decision: DecisionValueSchema,
  reason: Schema.optional(text(REVIEW_REASON_MAX)),
});

/**
 * `expect`: the item's snapshot (`REVIEW_STALE` otherwise, with the fresh change list in
 * `details`). A rejection writes a `drop` record at once; `requestChanges` hands the branch back.
 */
export const ReviewDecidePayload = Schema.Struct({
  itemId: Schema.String,
  expect: SnapshotSchema,
  decisions: Schema.optional(Schema.Array(ReviewDecisionInput).check(Schema.isMaxLength(REVIEW_DECISIONS_MAX))),
  requestChanges: Schema.optional(Schema.Struct({ reason: Schema.optional(text(REVIEW_REASON_MAX)) })),
});

/**
 * `idemKey` is the merge's `txId`; `acceptPending` adds the snapshot's pending entries to `include`.
 * An accepted origin dropped since, or a rejected one undropped since, is `REVIEW_STALE {reason:
 * acceptedDropped | rejectedUndropped, txIds}` (exit 4: the branch changed under the review); a
 * rewind of the source between the review's last check and the merge's write is `REVIEW_STALE
 * {reason: rewound}` (#355), as is one before a rejection's drops (`review.close`, `review.decide`).
 */
export const ReviewMergePayload = Schema.Struct({
  itemId: Schema.String,
  expect: SnapshotSchema,
  acceptPending: Schema.optional(Schema.Boolean),
  idemKey: Schema.String.check(Schema.isMinLength(1), Schema.isMaxLength(128)),
});
export const ReviewMergeSuccess = Schema.Struct({
  item: ReviewItemSchema,
  /** fin-store's `MergeReport` (generated). */
  merge: MergeReportSchema,
  /** The target moved since the snapshot (Decision 14); the reviewed transactions were still the only ones copied. */
  targetMoved: Schema.Boolean,
  /** The source was archived: an agent's branch with nothing left to merge into the target. */
  archived: Schema.Boolean,
}).pipe(Schema.encodeKeys({ item: "review" }));

export const ReviewClosePayload = Schema.Struct({
  itemId: Schema.String,
  state: Schema.Literals(["rejected", "dismissed"]),
});
export const ReviewCloseSuccess = Schema.Struct({ item: ReviewItemSchema }).pipe(Schema.encodeKeys({ item: "review" }));

/**
 * `review.policy` (`auth.admin`, human-only): `protected` entries are branch references,
 * resolved to ids; turning `autoMerge.enabled` on is `AUTO_MERGE_UNAVAILABLE` (Decision 19).
 */
export const ReviewPolicyPayload = Schema.Struct({
  projectId: Schema.String,
  /** The whole list; exclusive with `protect`/`unprotect` (`INVALID_REQUEST`). */
  protected: Schema.optional(Schema.Array(Schema.String).check(Schema.isMaxLength(REVIEW_PROTECTED_MAX))),
  /** Branches to add to / take off the CURRENT list, applied under the project's policy gate (no lost update). */
  protect: Schema.optional(Schema.Array(Schema.String).check(Schema.isMaxLength(REVIEW_PROTECTED_MAX))),
  unprotect: Schema.optional(Schema.Array(Schema.String).check(Schema.isMaxLength(REVIEW_PROTECTED_MAX))),
  requireReview: Schema.optional(Schema.Boolean),
  /** The whole setting: `roles` absent admits every role. */
  autoMerge: Schema.optional(AutoMergePolicySchema),
  challenge: ChallengeField,
});
export const ReviewPolicySuccess = Schema.Struct({ policy: BranchPolicySchema, old: BranchPolicySchema });
export const ReviewPolicyGetPayload = Schema.Struct({ projectId: Schema.String });
export const ReviewPolicyGetSuccess = Schema.Struct({ policy: BranchPolicySchema });

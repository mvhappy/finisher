// The review feature (#230): the `review.*` RPCs and `history.drop` (5E plan Decision 23, spec
// §8.6), their rules and their streams. Payloads are in `review-rpcs.ts` and `reviews.ts`. Review
// text (titles, summaries, comments, reasons) is content: never audited, never in an error.
import { Rpc } from "effect/rpc";
import { FinError } from "../errors.ts";
import { HistoryDropPayload, RecordSuccess } from "../history.ts";
import { ReviewClosePayload, ReviewCloseSuccess, ReviewCommentPayload, ReviewCommentSuccess, ReviewDecidePayload, ReviewIdPayload, ReviewListPayload, ReviewListSuccess, ReviewMergePayload, ReviewMergeSuccess, ReviewPolicyGetPayload, ReviewPolicyGetSuccess, ReviewPolicyPayload, ReviewPolicySuccess, ReviewRequestPayload, ReviewRequestSuccess, ReviewViewSchema, ReviewWatchPayload } from "../review-rpcs.ts";
import { ReviewWatchEventSchema } from "../reviews.ts";
import type { ResolverName, RulesFor } from "./rule.ts";

export const RPCS = [
  // A rejection made durable: a `drop` record on the target branch.
  Rpc.make("history.drop", { payload: HistoryDropPayload, success: RecordSuccess, error: FinError }),
  Rpc.make("review.request", { payload: ReviewRequestPayload, success: ReviewRequestSuccess, error: FinError }),
  Rpc.make("review.comment", { payload: ReviewCommentPayload, success: ReviewCommentSuccess, error: FinError }),
  Rpc.make("review.refresh", { payload: ReviewIdPayload, success: ReviewViewSchema, error: FinError }),
  Rpc.make("review.list", { payload: ReviewListPayload, success: ReviewListSuccess, error: FinError }),
  Rpc.make("review.get", { payload: ReviewIdPayload, success: ReviewViewSchema, error: FinError }),
  Rpc.make("review.watch", { payload: ReviewWatchPayload, success: ReviewWatchEventSchema, error: FinError, stream: true }),
  Rpc.make("review.decide", { payload: ReviewDecidePayload, success: ReviewViewSchema, error: FinError }),
  Rpc.make("review.merge", { payload: ReviewMergePayload, success: ReviewMergeSuccess, error: FinError }),
  Rpc.make("review.close", { payload: ReviewClosePayload, success: ReviewCloseSuccess, error: FinError }),
  Rpc.make("review.policy", { payload: ReviewPolicyPayload, success: ReviewPolicySuccess, error: FinError }),
  Rpc.make("review.policy.get", { payload: ReviewPolicyGetPayload, success: ReviewPolicyGetSuccess, error: FinError }),
] as const;

const PROJECT: ReadonlyArray<ResolverName> = ["project"];
const BRANCH: ReadonlyArray<ResolverName> = ["project", "branch"];
const REVIEW: ReadonlyArray<ResolverName> = ["review"];

export const RULES: RulesFor<typeof RPCS> = {
  // 5E Decision 17: a drop into a protected branch is a reviewer's (`review.decide`), elsewhere a write.
  "history.drop": {
    scopes: ["project.read"],
    resolve: BRANCH,
    writes: ["into"],
    protectedNeeds: "review.decide",
    escalate: (_, facts) => (facts.protectedTarget === true ? ["review.decide"] : ["project.write"]),
  },
  // The review workflow (5E Decision 23, spec §8.6). Opening one, commenting and refreshing are
  // `review.write` (an agent holds it); deciding, merging and closing are `review.decide` and
  // write the item's target (`drop`, `merge` or `branchSet` records) through the guard, so agent
  // branch limits and protected branches see it like any write's. The policy is human-only.
  "review.request": { scopes: ["review.write"], resolve: BRANCH, branchFields: [{ field: "source" }, { field: "into", default: "main" }] },
  "review.comment": { scopes: ["review.write"], resolve: REVIEW },
  "review.refresh": { scopes: ["review.write"], resolve: REVIEW },
  "review.list": { scopes: ["project.read"], resolve: PROJECT },
  "review.get": { scopes: ["project.read"], resolve: REVIEW },
  "review.watch": { scopes: ["project.read"], resolve: PROJECT },
  "review.decide": { scopes: ["review.decide"], resolve: REVIEW, writes: ["target"], protectedNeeds: "review.decide" },
  "review.merge": { scopes: ["review.decide"], resolve: REVIEW, writes: ["target"], protectedNeeds: "review.decide" },
  "review.close": { scopes: ["review.decide"], resolve: REVIEW, writes: ["target"], protectedNeeds: "review.decide" },
  "review.policy": { scopes: ["auth.admin"], resolve: PROJECT },
  "review.policy.get": { scopes: ["project.read"], resolve: PROJECT },
};

export const STREAMS: ReadonlyArray<(typeof RPCS)[number]["_tag"]> = ["review.watch"];

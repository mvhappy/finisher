// Sample payloads of the `review.*` RPCs; the mapped type makes a missing one a type error here.
import { type FinRpcTag, P, S } from "./shared.ts";

export const REVIEW_PAYLOADS: { readonly [T in Extract<FinRpcTag, `review.${string}`>]: Record<string, unknown> } = {
  "review.request": { projectId: P, source: "try", title: "Try" },
  "review.comment": { itemId: S, body: "ok" },
  "review.refresh": { itemId: S },
  "review.list": { projectId: P },
  "review.get": { itemId: S },
  "review.watch": { projectId: P },
  "review.decide": { itemId: S, expect: { sourceSeq: 1, targetSeq: 1, plannedAt: 0 }, decisions: [{ txId: "t1", decision: "accept" }] },
  "review.merge": { itemId: S, expect: { sourceSeq: 1, targetSeq: 1, plannedAt: 0 }, idemKey: "k" },
  "review.close": { itemId: S, state: "dismissed" },
  "review.policy": { projectId: P, requireReview: true },
  "review.policy.get": { projectId: P },
};

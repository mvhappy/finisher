// A CLI's own decisions in the runtime (plan 7D/7E auto modes, AM-3; owner 2026-11-16 and
// 2026-11-18): split from `runtime-engine.ts`, which hands each `harnessDecision` event here.
//
// - **Recorded, never invented.** A `harnessDecision` (Claude Code's classifier deny through
//   `system/permission_denied`, a Codex guardian review, or a call that completed with no
//   request Finisher saw) becomes an `approval` **session node** `{kind: "harness", providerId,
//   callId?, decision, by: "harness", reviewer, reason?, code?, risk?}`: `by` is the node's
//   decider (`policy | user | harness`), `reviewer` the event's (`classifier | guardian |
//   harness`). It opens no card, waits on nothing and answers nothing: the CLI has decided.
// - **Joined by `providerId`.** The node names its call's `callId` when the runtime already
//   stores a call of that provider id; a guardian review can complete before its command's
//   `item/started`, so a node may precede its call and is joined to it by `providerId` (nodes
//   stay append-only; nothing is reordered).
// - **Session nodes only** (owner, 2026-11-18, B2): the training journal records approvals from
//   store cards only and its trace type is fin-core's `DecidedBy {User, Policy}`, so nothing
//   here reaches the journal; training capture does not see harness decisions for now.
import type { ProviderEvent } from "@finisher/contracts";

export type HarnessDecisionEvent = Extract<ProviderEvent, { type: "harnessDecision" }>;

/** The `approval` node payload of a CLI's own decision (module docs). */
export function harnessDecisionNode(e: HarnessDecisionEvent, callId: string | undefined): Record<string, unknown> {
  return {
    kind: "harness",
    providerId: e.providerId,
    ...(callId === undefined ? {} : { callId }),
    decision: e.decision,
    by: "harness",
    reviewer: e.by,
    ...(e.reason === undefined ? {} : { reason: e.reason }),
    ...(e.code === undefined ? {} : { code: e.code }),
    ...(e.risk === undefined ? {} : { risk: e.risk }),
  };
}

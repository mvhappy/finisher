// The nodes `AgentRuntime` appends itself, built in one place (7G Task 1, split out of
// `runtime.ts` to keep it under the size limit): a user message, a steer, and the `notice` and
// `approval` nodes. Each answers the `NewNode` for `append`; moves only, the payloads are as
// they were inline. 7G Task 7 adds the `note` node here.

import type { RunTrigger } from "@finisher/contracts";
import type { NewNode } from "./store.ts";

/** A prompt's `userMessage` node (the run's first), with its attachments when it has any. */
export function userMessageNode(sessionId: string, runId: string, text: string, trigger: RunTrigger & ("prompt" | "steer"), attachments?: ReadonlyArray<unknown>): NewNode {
  return { sessionId, runId, kind: "userMessage", payload: { text, trigger, ...(attachments?.length ? { attachments } : {}) } };
}

/** A steer delivered to the live provider: a `userMessage` in the active run. */
export function steerNode(sessionId: string, runId: string, text: string): NewNode {
  return { sessionId, runId, kind: "userMessage", payload: { text, trigger: "steer" } };
}

/** The session's review request reached its branch head (7B Task 11): a `notice`, the run goes on. */
export function reviewNotice(sessionId: string, runId: string, review: { itemId: string | undefined; branch: string; headSeq: number }): NewNode {
  return { sessionId, runId, kind: "notice", payload: { review: { itemId: review.itemId, branch: review.branch, headSeq: review.headSeq } } };
}

/** The sandbox refused an operation of the session (7C): a `notice`. */
export function sandboxViolationNotice(sessionId: string, runId: string, v: { op: string; profile: string; rootKind: string }): NewNode {
  return { sessionId, runId, kind: "notice", payload: { sandboxViolation: { op: v.op, profile: v.profile, rootKind: v.rootKind } } };
}

/** A persistent warning of the `agent` profile (F2: `SANDBOX_DISABLED`, spec §8.9): a `notice`. */
export function sandboxWarningNotice(sessionId: string, runId: string, w: { code: string; details: Record<string, unknown> }): NewNode {
  return { sessionId, runId, kind: "notice", payload: { sandbox: { code: w.code, ...w.details } } };
}

/** A card the chain opened (7B Task 4): its `approval` node. */
export function approvalNode(sessionId: string, runId: string, payload: Record<string, unknown>): NewNode {
  return { sessionId, runId, kind: "approval", payload };
}

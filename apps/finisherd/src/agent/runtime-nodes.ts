// The nodes `AgentRuntime` appends itself, built in one place (7G Task 1, split out of
// `runtime.ts` to keep it under the size limit): a user message, a steer, and the `notice` and
// `approval` nodes. Each answers the `NewNode` for `append`; moves only, the payloads are as
// they were inline. 7G Task 7 adds the `note` node here. A person's message stores what they
// said (`saidPayload`, #319); `deliverSteer` is where a steer goes, and
// `sandboxNotices` writes a sandboxed instance's warnings (both moved out of `runtime.ts`).

import type { RunTrigger, SessionStatus } from "@finisher/contracts";
import { providerText, type Said, saidPayload } from "./client-context.ts";
import { call, type Live } from "./runtime-live.ts";
import type { Appended, NewNode } from "./store.ts";
import { sessionWarnings } from "./warnings.ts";

/** A prompt's `userMessage` node (the run's first), with its attachments when it has any. */
export function userMessageNode(sessionId: string, runId: string, said: Said, trigger: RunTrigger & ("prompt" | "steer"), attachments?: ReadonlyArray<unknown>): NewNode {
  return { sessionId, runId, kind: "userMessage", payload: { ...saidPayload(said), trigger, ...(attachments?.length ? { attachments } : {}) } };
}

/** A steer delivered to the live provider: a `userMessage` in the active run. */
export function steerNode(sessionId: string, runId: string, said: Said): NewNode {
  return { sessionId, runId, kind: "userMessage", payload: { ...saidPayload(said), trigger: "steer" } };
}

/** What `deliverSteer` reads of the session (all read before the steer goes anywhere). */
export interface SteerTarget {
  readonly sessionId: string;
  readonly status: SessionStatus;
  readonly live: Live | undefined;
  /** Holds the steer with the session's run waiting for a live slot; undefined when it has none. */
  hold(said: Said): Promise<unknown>;
  append(n: NewNode): Promise<Appended>;
}

/**
 * `agent.session.steer`'s delivery (Decision 6): a run waiting for a slot takes it into its first
 * turn; a running turn takes it when its provider steers (the node stores the typed text and
 * context, the provider gets `providerText`), else it is held for the next run. Undefined when no
 * run takes it (the caller starts one).
 */
export async function deliverSteer(t: SteerTarget, said: Said): Promise<{ queued: boolean } | undefined> {
  if (await t.hold(said)) return { queued: true };
  const live = t.live;
  if ((t.status !== "running" && t.status !== "waitingApproval") || !live?.runId) return undefined;
  if (!live.caps.steer) {
    live.held.push(said);
    return { queued: true };
  }
  const { node } = await t.append(steerNode(t.sessionId, live.runId, said));
  const err = await call(live.provider.steer({ text: providerText(said), nodeId: node.id, at: node.createdAt }));
  if (err) throw err;
  return { queued: false };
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

/**
 * Once per opened instance of a sandboxed session: a `notice` per persistent warning of the
 * `agent` profile (F2, spec §8.9) and of its own sandbox (O5), so a person sees it on the session.
 */
export async function sandboxNotices(live: Live, runId: string, append: (n: NewNode) => Promise<unknown>): Promise<void> {
  if (live.sandbox === undefined || live.noticed) return;
  live.noticed = true;
  for (const w of sessionWarnings(live.sandbox)) await append(sandboxWarningNotice(live.sessionId, runId, w));
}

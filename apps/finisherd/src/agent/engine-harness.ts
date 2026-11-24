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
// - **A request's context** (`requestContext`, moved here from the engine so it keeps call
//   sites only): what `provider-requests.ts` decides a `request` with, from the live instance:
//   among it the workspace its sandbox captured at open (`session-workspace.ts`, #374).
import type { ProviderEvent, Session } from "@finisher/contracts";
import type { RequestContext, RequestEvent } from "./provider-requests.ts";
import { call, type Live } from "./runtime-live.ts";
import { type SessionSandbox, unconfinedOf } from "./sandbox.ts";
import type { SessionWorkspace } from "./session-workspace.ts";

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

/**
 * The context of request `e` of `live`'s run `runId` (module docs): its answer goes back to the
 * instance; `unconfined`, `cliHome` and `workspace` are its session sandbox's; `callId` is the
 * stored call the request names, when the provider names one.
 */
export function requestContext(live: Live, session: Session, runId: string, e: RequestEvent, node: RequestContext["node"], log: RequestContext["log"]): RequestContext {
  return {
    session,
    runId,
    node,
    respond: (a) => call(live.provider.respond(e.id, a)),
    log,
    ...{ unconfined: unconfinedOf(live.sandbox), cliHome: live.sandbox?.cliHome, workspace: capturedOf(live.sandbox) },
    callId: e.providerId === undefined ? undefined : live.calls.get(e.providerId)?.callId,
  };
}

/** The workspace `sb` captured at open (`session-workspace.ts`), or undefined: no sandbox, or one that did not capture it. */
const capturedOf = (sb: SessionSandbox | undefined): SessionWorkspace | undefined => (sb?.workspaceGiven === undefined ? undefined : { real: sb.workspace, given: sb.workspaceGiven });

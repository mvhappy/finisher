// Who may resume a session, and what a resume resends (plan 7B Decision 16 as amended by the
// owner decision 2026-11-13; plan 7D Decision 13).
//
// - **The interrupt's cause** is the session's `statusReason` (the state machine records one on
//   every interrupt and keeps the first while the session stays interrupted): an
//   `agent.session.interrupt` by the session's parent is `parentInterrupt`, by any other agent
//   `agentInterrupt`, by a person `userInterrupt`. Not `parentInterrupted`: that is the cascade
//   of the parent's own interruption (`subagents.ts`), a person's or a budget's doing.
// - **A parent agent resumes its own child only when the child is interrupted by that parent's
//   own interrupt** (`parentInterrupt`, the parent being the session's only one). Every other
//   cause (a budget stop, a person's interrupt, a `finisherd` crash, a provider exit, the
//   cascade) still needs a person: `SCOPE_DENIED {reason: "interruptedByOther"}`; a session not
//   its child `{reason: "notOwnChild"}`. A child that is not interrupted is left to the
//   runtime's own answer (a resume of an idle session changes nothing). People resume anything
//   in reach. Checked at stage 4 (`reach.ts`) and again in the runtime's serialised resume.
// - **`resendReturned`**: the texts of the last `notice {steerReturned}` of the session's last
//   run, in order, joined as the runtime joins held steers (`\n\n`), become the resume's prompt,
//   with the newest `clientContext` among them (#319) unless the resume carries its own (an
//   empty one: none). Only entries whose stored node is a person's steer (`userMessage
//   {trigger: "steer"}`, read by the entry's node id) are resent, each with that node's text and
//   context (never the entry's): a hook block, an entry without a node id and one whose node is
//   gone never are, even in a notice stored before 8J Task 6 (first-class plugins spec §6.3 M1a
//   point 5). The last notice is the batch even when nothing in it is resent (`returned` keeps a
//   batch with dropped entries, empty): an earlier batch is never resurrected.
import { type ClientContext, type FinError, isAgentSession, type Principal, type Session } from "@finisher/contracts";
import { finError } from "../errors.ts";
import { joinSaid, type Said, said, storedSteers } from "./client-context.ts";
import type { AgentStore } from "./store.ts";

export const PARENT_INTERRUPT = "parentInterrupt";

/** The `statusReason` an `agent.session.interrupt` of `s` by `by` records. */
export function interruptReason(s: Session, by: Principal): string {
  if (!isAgentSession(by)) return "userInterrupt";
  return s.parent === by.id ? PARENT_INTERRUPT : "agentInterrupt";
}

/** Why `by` may not resume `s` (`SCOPE_DENIED`), or null. */
export function resumeDenied(s: Session | undefined, by: Principal): FinError | null {
  if (!isAgentSession(by)) return null;
  const deny = (reason: string, message: string, extra: Record<string, unknown> = {}) =>
    finError("SCOPE_DENIED", message, { tag: "agent.session.resume", scopes: [], principal: "agent", reason, ...extra }, "Ask a person to resume it (`finisherd agent resume <id>`).");
  if (s === undefined || s.parent !== by.id) return deny("notOwnChild", "a session resumes only its own children");
  if (s.status === "interrupted" && s.statusReason !== PARENT_INTERRUPT) {
    return deny("interruptedByOther", "a session resumes its child only after its own interrupt", { statusReason: s.statusReason ?? null });
  }
  return null;
}

const PAGE = 1000;

/** The steers of the last `steerReturned` notice of `s`'s last run, joined (`joinSaid`); `INVALID_REQUEST` when there is none. */
export async function returnedSteers(store: AgentStore, s: Session): Promise<Said> {
  const run = store.runs(s.id).at(-1);
  let last: unknown;
  if (run !== undefined) {
    for (let from = 1; ; ) {
      const page = store.nodes(s.id, from, PAGE);
      for (const n of page) {
        if (n.runId !== run.id || n.kind !== "notice") continue;
        const p = (await store.payload(n)) as { steerReturned?: unknown } | null;
        if (p?.steerReturned !== undefined) last = p.steerReturned;
      }
      if (page.length < PAGE) break;
      from = page.at(-1)!.seq + 1;
    }
  }
  const texts = storedSteers(await personSteers(store, s.id, last));
  if (texts.length === 0) {
    throw finError("INVALID_REQUEST", "the session's last run handed no steers back", { field: "resendReturned", reason: "noSteerReturned", sessionId: s.id }, "resume it with a prompt instead");
  }
  return joinSaid(texts);
}

/** `steerReturned` with only the steers whose stored node is a person's steer (an unreadable node is not), each as that node stored it: its text and context, never the entry's. */
async function personSteers(store: AgentStore, sessionId: string, steerReturned: unknown): Promise<unknown> {
  const steers = (steerReturned as { steers?: unknown } | null)?.steers;
  if (!Array.isArray(steers)) return steerReturned;
  const kept = await Promise.all(
    steers.map(async (x: { nodeId?: unknown } | null) => {
      if (typeof x?.nodeId !== "string") return [];
      const node = await store.stored(sessionId, x.nodeId).catch(() => undefined);
      const m = node?.kind === "userMessage" ? (node.payload as { text?: unknown; trigger?: unknown; clientContext?: unknown } | null) : undefined;
      return m?.trigger === "steer" && typeof m.text === "string" ? [{ text: m.text, clientContext: m.clientContext }] : [];
    }),
  );
  return { ...(steerReturned as object), steers: kept.flat() };
}

/**
 * A resume's prompt: `given`, or (`resendReturned`) the steers handed back; never both. A call
 * that supplies `context` decides it, an empty one meaning "no context": the returned steers'
 * context is used only when the call has none.
 */
export async function resendPrompt(store: AgentStore, s: Session, given: string | undefined, resendReturned: boolean, context?: ClientContext): Promise<Said | undefined> {
  if (!resendReturned) return given === undefined ? undefined : said(given, context);
  if (given !== undefined) throw finError("INVALID_REQUEST", "a resume takes a prompt or resendReturned, not both", { field: "resendReturned", reason: "promptAndResend" }, "drop one of them");
  const back = await returnedSteers(store, s);
  return context === undefined ? back : said(back.text, context);
}

/** A resume's prompt for `by` (`resumeDenied` first): read in the resume's turn, before its `UserPrompt` hook (7F). */
export async function resumePrompt(store: AgentStore, s: Session, by: Principal, given: string | undefined, resendReturned: boolean, context?: ClientContext): Promise<Said | undefined> {
  const denied = resumeDenied(s, by);
  if (denied !== null) throw denied;
  return resendPrompt(store, s, given, resendReturned, context);
}

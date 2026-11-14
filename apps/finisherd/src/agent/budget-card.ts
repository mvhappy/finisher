// The way back from a budget stop (sub-project 7 §13; owner decision 2026-11-14, the recovery
// gap the 7D Task 16 re-check found). A budget stop leaves the session `interrupted` with one
// open `budget` card, and approving that card is the only thing that raises the budget. So while
// the card is open and its budget has no room again, a resume, a prompt or a steer of the
// session is refused `BUDGET_EXCEEDED` naming that card (`details.approval`, and the `fix`), and
// the card is shown again to the session's watchers (the same card: its own id and row, never a
// second one). The refusal changes nothing: the card stays open (a resume no longer expires it),
// the session stays `interrupted`, nothing runs and nothing is charged. Approving it raises the
// budget and resumes the session (`Runtime.approve`).
//
// "Room again" is read from the card itself, not from the ledger's `used`: a stop also comes from
// a projection (`Budget.canCall`: used + reserved + projected over the limit) while `used` is
// still below the limit. The card's `subject` is the reading that stopped the session `{kind,
// used, limit}`; its budget has room again when that kind's limit is now above the card's (a
// raise some other way), or, for the server's daily money cap, when the UTC day is no longer the
// card's. Then the resume goes on as before and the card, with nothing left to approve, is
// expired by it (`session.ts`). The daily cap is no session's budget (`Budget.raiseAll` cannot
// raise it), so its card's fix names the next UTC day instead of `approve --add`.
import type { Approval, FinError, Session, WatchItem } from "@finisher/contracts";
import { finError } from "../errors.ts";
import type { Budget, LimitKind, Reading } from "./budget.ts";
import { utcDay } from "./ledger.ts";
import type { AgentStore } from "./store.ts";

/** The session's open budget card (the newest, should there be more), or undefined. */
export function openBudgetCard(approvals: readonly Approval[]): Approval | undefined {
  return approvals.filter((a) => a.kind === "budget" && a.status === "open").at(-1);
}

/** The reading a budget card shows (`RuntimeEngine.stop` writes it); null for any other subject. */
function subjectOf(card: Approval): Reading | null {
  const s = card.subject as { kind?: unknown; used?: unknown; limit?: unknown } | null;
  if (s === null || typeof s !== "object" || typeof s.kind !== "string" || typeof s.used !== "number" || typeof s.limit !== "number") return null;
  return { kind: s.kind as LimitKind, used: s.used, limit: s.limit };
}

/** Whether `card`'s budget has room again without it: its kind's limit above the card's, or a new UTC day for the daily cap. */
function roomAgain(card: Approval, at: Reading, readings: readonly Reading[], now: number): boolean {
  if (at.kind === "dailyMoney" && utcDay(now) !== utcDay(card.requestedAt)) return true;
  const r = readings.find((x) => x.kind === at.kind);
  return r !== undefined && r.limit > at.limit;
}

/** `BUDGET_EXCEEDED` naming `card` and the reading it shows. */
function cardError(card: Approval, at: Reading): FinError {
  const details = { kind: at.kind, used: at.used, limit: at.limit, approval: card.id };
  if (at.kind !== "dailyMoney") {
    return finError("BUDGET_EXCEEDED", `the session's ${at.kind} budget is used up`, details, `raise it with \`finisherd agent approve ${card.id} allow --add <amount>\``);
  }
  const day = utcDay(card.requestedAt);
  return finError(
    "BUDGET_EXCEEDED",
    "the server's daily money budget is used up",
    details,
    `the server's money for ${day} (UTC) is used up; it clears at 00:00 UTC, then \`finisherd agent resume ${card.sessionId}\` (approval ${card.id} waits until then: approving it cannot raise the server's day)`,
  );
}

/**
 * The refusal of a resume or a run of `s` while it waits on its budget card: `s` is
 * `interrupted`, the card is open and its budget (`b`, at `now`) has no room again; null when any
 * of that does not hold. With a refusal the card is shown again to the session's watchers
 * (`hub`): an `approvalOpened` of the same card. Not through the hooks' tap
 * (`RuntimeEngine.publish`): its `Approval` hook fired once, at the open (7F Decision 18).
 */
export function cardRefusal(s: Session, store: Pick<AgentStore, "approvals">, b: Budget, hub: { publish(sessionId: string, item: WatchItem): void }, now: number): FinError | null {
  if (s.status !== "interrupted") return null;
  const card = openBudgetCard(store.approvals(s.id));
  const at = card === undefined ? null : subjectOf(card);
  if (card === undefined || at === null || roomAgain(card, at, b.readings(), now)) return null;
  hub.publish(s.id, { type: "approvalOpened", approval: card });
  return cardError(card, at);
}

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
// used, limit}`; its kind has room again when that kind's limit is now above the card's (a
// raise some other way), or, for the server's daily money cap, when the UTC day is no longer the
// card's. Even then the card holds while anything else of the session's budget is used up
// (`Budget.spent`: a late result charged after the stop opens no second card, another day's money
// spent by other sessions, a raise short of what was used): the refusal then names that reading,
// and the card is still the way back. Only with nothing used up does the resume go on as before,
// and the card, with nothing left to approve, is expired by it (`session.ts`). The daily cap is
// no session's budget (`Budget.raiseAll` cannot raise it), so its fix names the next UTC day
// instead of `approve --add`; a session kind other than the card's own is raised with `--kind`
// (the console reads `--add` in the card's own kind otherwise).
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

/** `BUDGET_EXCEEDED` naming `card` and the reading `r` that holds the session (at `now`). */
function cardError(card: Approval, own: Reading, r: Reading, now: number): FinError {
  const details = { kind: r.kind, used: r.used, limit: r.limit, approval: card.id };
  if (r.kind !== "dailyMoney") {
    const kind = r.kind === own.kind ? "" : ` --kind ${r.kind}`;
    return finError("BUDGET_EXCEEDED", `the session's ${r.kind} budget is used up`, details, `raise it with \`finisherd agent approve ${card.id} allow${kind} --add <amount>\``);
  }
  // Today's: a daily card's own day while it holds, else the day that is used up now.
  const day = utcDay(now);
  return finError(
    "BUDGET_EXCEEDED",
    "the server's daily money budget is used up",
    details,
    `the server's money for ${day} (UTC) is used up; it clears at 00:00 UTC, then \`finisherd agent resume ${card.sessionId}\` (approval ${card.id} waits until then: approving it cannot raise the server's day)`,
  );
}

/**
 * The refusal of a resume or a run of `s` while it waits on its budget card: `s` is
 * `interrupted`, the card is open, and its own kind has no room again or something else of the
 * budget (`b`, at `now`) is used up; null when any of that does not hold. With a refusal the card
 * is shown again to the session's watchers (`hub`): an `approvalOpened` of the same card. Not
 * through the hooks' tap (`RuntimeEngine.publish`): its `Approval` hook fired once, at the open
 * (7F Decision 18). `Budget.spent`, not `check`: a refusal hands out no 80 % notice.
 */
export function cardRefusal(s: Session, store: Pick<AgentStore, "approvals">, b: Budget, hub: { publish(sessionId: string, item: WatchItem): void }, now: number): FinError | null {
  if (s.status !== "interrupted") return null;
  const card = openBudgetCard(store.approvals(s.id));
  const at = card === undefined ? null : subjectOf(card);
  if (card === undefined || at === null) return null;
  const held = roomAgain(card, at, b.readings(), now) ? b.spent() : at;
  if (held === null) return null;
  hub.publish(s.id, { type: "approvalOpened", approval: card });
  return cardError(card, at, held, now);
}

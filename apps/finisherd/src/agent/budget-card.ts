// The way back from a budget stop (sub-project 7 §13; owner decision 2026-11-14, the recovery
// gap the 7D Task 16 re-check found). A budget stop leaves the session `interrupted` with one
// open `budget` card, and approving that card is the only thing that raises the budget. So while
// the card is open and the budget is still used up, a resume, a prompt or a steer of the session
// is refused `BUDGET_EXCEEDED` naming that card (`details.approval`, and the `fix`), and the card
// is shown again to the session's watchers (the same card: its own id and row, never a second
// one). The refusal changes nothing: the card stays open (a resume no longer expires it), the
// session stays `interrupted`, nothing runs and nothing is charged. Approving it raises the
// budget and resumes the session (`Runtime.approve`). When the budget has room again without
// the card (another raise, the next UTC day for the daily cap), the resume goes on as before and
// the card, with nothing left to approve, is expired by it (`session.ts`).
import type { Approval, FinError, Session, WatchItem } from "@finisher/contracts";
import type { Budget } from "./budget.ts";
import { budgetError } from "./runtime-deps.ts";
import type { AgentStore } from "./store.ts";

/** The session's open budget card (the newest, should there be more), or undefined. */
export function openBudgetCard(approvals: readonly Approval[]): Approval | undefined {
  return approvals.filter((a) => a.kind === "budget" && a.status === "open").at(-1);
}

/**
 * The refusal of a resume or a run of `s` while it waits on its budget card: `s` is
 * `interrupted`, the card is open and the budget (`b`) still used up; null when any of that does
 * not hold. With a refusal the card is shown again to the session's watchers (`hub`): an
 * `approvalOpened` of the same card. Not through the hooks' tap (`RuntimeEngine.publish`): its
 * `Approval` hook fired once, at the open (7F Decision 18).
 */
export function cardRefusal(s: Session, store: Pick<AgentStore, "approvals">, b: Budget, hub: { publish(sessionId: string, item: WatchItem): void }): FinError | null {
  if (s.status !== "interrupted") return null;
  const card = openBudgetCard(store.approvals(s.id));
  const r = card === undefined ? null : b.exhausted();
  if (card === undefined || r === null) return null;
  hub.publish(s.id, { type: "approvalOpened", approval: card });
  return budgetError(r, card);
}

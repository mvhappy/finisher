// The way back from a budget stop (sub-project 7 §13; owner decision 2026-11-14, the recovery
// gap the 7D Task 16 re-check found). A budget stop leaves the session `interrupted` with one
// open `budget` card, and approving that card is the only thing that raises the budget. So while
// the card is open and its budget has no room again, a resume, a prompt or a steer of the
// session is refused `BUDGET_EXCEEDED` naming that card (`details.approval`, and the `fix`), and
// the card is shown again to the session's watchers (the same card: its own id and row, never a
// second one). The refusal changes nothing: the card stays open (a resume no longer expires it),
// the session stays `interrupted`, nothing runs and nothing is charged. Approving it raises the
// budget and resumes the session (`Runtime.approve`); an approval that would leave the budget
// without room is refused the same way, raising nothing (`approvalRefusal`, owner answer
// 2026-11-15), and the card has no TTL while it holds the session (`heldBudgetCard`).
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
import { type BudgetKind, BUDGET_KINDS, utcDay } from "./ledger.ts";
import type { AgentStore } from "./store.ts";

/** The session's open budget card (the newest, should there be more), or undefined. */
export function openBudgetCard(approvals: readonly Approval[]): Approval | undefined {
  return approvals.filter((a) => a.kind === "budget" && a.status === "open").at(-1);
}

/**
 * Whether `a` is an open budget card its session `s` waits on (still there, `interrupted`): such
 * a card has no TTL (owner answer 2026-11-15, Q2 (a); the store's `HELD_BUDGET` in SQL).
 */
export function heldBudgetCard(a: Approval, s: Session | undefined): boolean {
  return a.kind === "budget" && a.status === "open" && s?.status === "interrupted";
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

/** A raise as the RPC carries it (`BudgetRaise`, `agent.approval.answer`'s `add`). */
export type Amounts = { readonly tokens?: number; readonly moneyMicros?: number; readonly wallMs?: number };
type Wire = keyof Amounts;
const WIRE: Record<BudgetKind, Wire> = { tokens: "tokens", money: "moneyMicros", wallMs: "wallMs" };
const isSessionKind = (k: LimitKind): k is BudgetKind => k in WIRE;

/** Micro-USD as the console's `--add` reads USD: `2.5`, `0.000001`, `10`. */
export function usd(micros: number): string {
  return (micros / 1_000_000).toFixed(6).replace(/\.?0+$/, "");
}

/** `v` of `kind` as `--kind <kind> --add` reads it: a count, USD, or seconds (rounded up). */
function addArg(kind: BudgetKind, v: number): string {
  return kind === "money" ? usd(v) : kind === "wallMs" ? `${Math.ceil(v / 1000)}s` : String(v);
}

/** `v` more of `kind` for a person: `tokens: 4011 more`, `money: 2.5 USD more`, `wall clock: 61s more`. */
function amountText(kind: BudgetKind, v: number): string {
  return kind === "money" ? `money: ${usd(v)} USD more` : kind === "wallMs" ? `wall clock: ${Math.ceil(v / 1000)}s more` : `tokens: ${v} more`;
}

/** The next 00:00 UTC after `now`, as an ISO date-time. */
function nextUtcMidnight(now: number): string {
  const d = new Date(now);
  return new Date(Date.UTC(d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate() + 1)).toISOString();
}

/**
 * The refusal of an `allow` of budget `card` once `add` is raised (owner answer 2026-11-15, Q1 (a);
 * `Runtime.approve` calls it in the answer's transaction, after the raise, and a refusal rolls
 * both back): null when the budget then has room by the resume's own rule (`cardRefusal`: the
 * card's kind has room again and `Budget.spent` finds nothing else used up), else
 * `BUDGET_EXCEEDED {kind, used, limit, approval, needed, clearsAt?}` naming the card and the
 * first reading still used up. `needed` is, per session kind still used up, the least more it
 * needs (the RPC's units: tokens, micro-USD, ms); the server's day cannot be raised, so it adds
 * `clearsAt` (the next 00:00 UTC) instead. The fix is the whole command: each kind raised by what
 * was asked plus what is short.
 */
export function approvalRefusal(card: Approval, b: Budget, add: Amounts, now: number): FinError | null {
  const at = subjectOf(card);
  if (at === null) return null;
  const readings = b.readings();
  const held: Reading[] = [];
  const needed: { -readonly [K in Wire]?: number } = {};
  const need = (r: Reading, n: number) => {
    // A later reading of the same kind (the ledger's, with what is held) replaces the card's.
    const i = held.findIndex((x) => x.kind === r.kind);
    if (i < 0) held.push(r);
    else held[i] = r;
    if (isSessionKind(r.kind)) needed[WIRE[r.kind]] = Math.max(needed[WIRE[r.kind]] ?? 0, n);
  };
  if (!roomAgain(card, at, readings, now)) {
    const r = readings.find((x) => x.kind === at.kind);
    // The card's kind needs a limit above the card's (a projection's stop has `used` below it).
    need({ kind: at.kind, used: at.used, limit: r?.limit ?? at.limit }, at.limit + 1 - (r?.limit ?? at.limit));
  }
  for (const r of b.spentAll()) need(r, r.used - r.limit + 1);
  if (held.length === 0) return null;
  const daily = held.some((r) => r.kind === "dailyMoney");
  const first = held.find((r) => r.kind === at.kind) ?? held[0]!;
  const pairs = BUDGET_KINDS.flatMap((k) => {
    const total = (add[WIRE[k]] ?? 0) + (needed[WIRE[k]] ?? 0);
    return total > 0 ? [`--kind ${k} --add ${addArg(k, total)}`] : [];
  }).join(" ");
  const short = BUDGET_KINDS.flatMap((k) => (needed[WIRE[k]] === undefined ? [] : [amountText(k, needed[WIRE[k]]!)]));
  const parts = [...short, ...(daily ? ["the server's daily money, which clears at 00:00 UTC"] : [])];
  const command = `\`finisherd agent approve ${card.id} allow${pairs === "" ? "" : ` ${pairs}`}\``;
  const fix = !daily
    ? `raise it in one approval: ${command}`
    : `the server's money for ${utcDay(now)} (UTC) is used up; it clears at 00:00 UTC, then ${pairs === "" ? `\`finisherd agent resume ${card.sessionId}\` (or ${command})` : command}`;
  return finError(
    "BUDGET_EXCEEDED",
    `approval ${card.id} would leave the session's budget used up (${parts.join("; ")}): nothing was raised and the card stays open`,
    { kind: first.kind, used: first.used, limit: first.limit, approval: card.id, needed, ...(daily ? { clearsAt: nextUtcMidnight(now) } : {}) },
    fix,
  );
}

/**
 * `Runtime.approve`'s raise of an allowed budget `card` (in the answer's transaction): `add`
 * raised, then refused with `approvalRefusal`'s error while the budget still has no room, which
 * rolls the raise and the answer back (owner answer 2026-11-15).
 */
export function raiseWithRoom(card: Approval, b: Budget, add: Amounts, now: number): void {
  const noticed = b.noticedKinds();
  b.raiseAll({ tokens: add.tokens, money: add.moneyMicros, wallMs: add.wallMs });
  const refused = approvalRefusal(card, b, add, now);
  if (refused !== null) {
    // The ledger rolls back with the transaction; the in-memory notices go back by hand, so a
    // refused raise does not let an 80 % notice fire twice.
    b.restoreNoticed(noticed);
    throw refused;
  }
}

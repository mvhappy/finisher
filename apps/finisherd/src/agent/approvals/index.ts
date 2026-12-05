// Durable approvals for agents' asks (sub-project 7B Task 4, Decisions 8 and 9; spec §7.3 and
// §1.7 item 4). Task 5 adds one-time grants, waits and answers to the same `Approvals`.
//
// - **Who asks, quotas, node and journal:** `ask.ts`.
// - **Subject and argsHash** (what a card shows, what an approval covers, the keyed hash):
//   `cards.ts`.
// - **Answers and remember:** `remember.ts`.
// - **`plugin` cards** (8G Decision 5): the server's own card for an agent's publish or paid call,
//   written by `pluginCardOf` (`cards.ts`) and opened through `askPlugin` (`plugin.ts`) or
//   `Approvals.ask(s, "plugin", …)`.
// - **Grants (Task 5, Decision 10).** An `allow` answer is a one-time grant of exactly
//   `(sessionId, kind, command, argsHash)`, the hash computed as the card's was; a `rule` card's
//   grant is consumed by `rule` asks only and a `plugin` card's by `plugin` asks only (8G
//   Decision 5; `plugin.ts` consumes those). When a rule asks
//   again, `commandRules` (`grantPort`) consumes the oldest such grant in `control.db` before
//   the handler runs, recording the call's idempotency key (the payload's `idemKey`, else the
//   write's `txId`, else its `FIN_CALL`, else a fresh id), and the call goes ahead; a second
//   identical request, other arguments or another session find none and ask. The write commits in the project's store,
//   the grant in `control.db`: consuming first means a crash between them loses the grant (the
//   agent asks again) and never doubles a write (owner decision 2026-11-08). A handler that
//   fails without committing gives it back (`restoreGrant`, through the chain's `undo`). A grant
//   expires with its approval.
// - **Waits (Decision 11).** `wait(id, timeoutMs)` answers `allow`, `deny`, `expired` (also an
//   open card past its `expiresAt`) or, at the deadline (by the injected clock, and in real
//   time whatever that clock does), `pending`; an answer wakes it at once (`notify`), else it
//   looks again every `WAIT_POLL_MS`. A wait ends when its fiber is interrupted (the RPC of a
//   client that went away) or the caller's signal aborts; a session has at most
//   `MAX_WAITS_PER_SESSION` waits at a time, past it `APPROVAL_LIMIT {waits, limit, scope}`.
import type { Approval, ApprovalDecision, FinError, ListedRule, Principal, RememberScope, Session } from "@finisher/contracts";
import { Effect } from "effect";
import type { ControlStore } from "../../control/db.ts";
import { finError, toFinError } from "../../errors.ts";
import { heldBudgetCard } from "../budget-card.ts";
import type { Clock } from "../clock.ts";
import type { AgentStore } from "../store.ts";
import { approvalNotFound } from "../session-access.ts";
import { type AskedKind, type GrantKind, Grants, OpenApprovals } from "../store-approvals.ts";
import type { AnswerNow } from "../remember.ts";
import { BUDGETS } from "@finisher/contracts/budgets";
import { askCard, type AskResult } from "./ask.ts";
import type { Subject } from "./cards.ts";
import { answerCard, type Remembered } from "./remember.ts";

export type { AskedKind, GrantKind } from "../store-approvals.ts";
export { agentAsk, approvalLimit, type Asked, type AskResult, type AskSessions, MAX_OPEN_PER_SERVER, MAX_OPEN_PER_SESSION, RULE_APPROVAL_TTL_MS } from "./ask.ts";
export { APPROVAL_KEY_FILE, approvalKey, ARGS_DISPLAY_MAX, argsHash, canonicalJson, type CardAsk, cardOf, isDryRun, moneyText, type PluginCard, pluginCardOf, requestArgs, spellingOf, type Subject, subjectOf } from "./cards.ts";
export { askPlugin, type PluginApproval, type PluginAskDeps } from "./plugin.ts";
export { isWorkspaceCard, notRememberable, REMEMBER_SCOPES, type Remembered, rememberable, scopeRefused, scopesOf } from "./remember.ts";

/** `agent.approval.wait`'s cap (spec §7.3). */
const APPROVAL_WAIT_MAX = BUDGETS.serverWaitMs.approval;

/** Waits one session may have at a time (past it `APPROVAL_LIMIT`). */
export const MAX_WAITS_PER_SESSION = 4;

/** How often a wait looks at its card again when no answer woke it (ms of real time). */
export const WAIT_POLL_MS = 250;

export type WaitOutcome = "allow" | "deny" | "expired" | "pending";

/** An answer: the approval, and what a `remember` added (`remember.ts`). */
export interface Answered {
  readonly approval: Approval;
  readonly rule?: ListedRule;
  readonly notice?: string;
}

/** The approvals port (plan 7B's frozen interface; `answer` also says what it remembered). */
export interface Approvals {
  ask(s: Session, kind: AskedKind, subject: Subject, argsHash: string): Effect.Effect<AskResult, FinError>;
  /** `kind`: the card kind whose grant is consumed (`rule` when left out; 8G Decision 5). */
  consumeGrant(sessionId: string, command: string, argsHash: string, idem: string, kind?: GrantKind): Effect.Effect<boolean>;
  restoreGrant(sessionId: string, idem: string, approvalId?: string, kind?: GrantKind): Effect.Effect<void>;
  wait(id: string, timeoutMs: number, signal?: AbortSignal): Effect.Effect<WaitOutcome, FinError>;
  answer(id: string, decision: ApprovalDecision, by: Principal, remember?: RememberScope): Effect.Effect<Answered, FinError>;
}

/** `APPROVAL_LIMIT {waits, limit, scope}` (exit 4): a session already waits on `MAX_WAITS_PER_SESSION` cards. */
function waitLimit(waits: number): FinError {
  return finError(
    "APPROVAL_LIMIT",
    `this session already has ${waits} approval waits running, its most`,
    { waits, limit: MAX_WAITS_PER_SESSION, scope: "session" },
    "Wait on one approval at a time: let a running wait end before starting another.",
  );
}

export interface ApprovalsDeps {
  readonly control: ControlStore;
  readonly store: AgentStore;
  readonly clock: Clock;
  /** A new card's node and watch item (`Runtime.approvalOpened`); best effort, the row stands. */
  readonly opened?: (s: Session, a: Approval, node: Record<string, unknown>) => void | Promise<void>;
  /** Records a person's answer (`Runtime.approve`, which also settles a provider request). */
  readonly approve?: (id: string, decision: ApprovalDecision, by: Principal) => Effect.Effect<{ approval: Approval }, FinError>;
  /** Writes the rule a `remember` asks for (`remember.ts`), synchronously; `now`: `portableNow`'s answer. */
  readonly remember?: (a: Approval, decision: ApprovalDecision, scope: RememberScope, by: Principal, now?: AnswerNow) => Remembered;
  /** The card's portable name and workspace at answer time, looked up off the loop before the write (`remember.ts` `portableNowOf`; #717, #530). */
  readonly portableNow?: (a: Approval, scope: RememberScope) => Promise<AnswerNow | undefined>;
}

export class AgentApprovals implements Approvals {
  readonly #d: ApprovalsDeps;
  readonly #open: OpenApprovals;
  readonly #grants: Grants;
  readonly #waiters = new Map<string, Set<() => void>>();
  /** Running waits by session (`MAX_WAITS_PER_SESSION`). */
  readonly #waits = new Map<string, number>();

  constructor(d: ApprovalsDeps) {
    this.#d = d;
    this.#open = new OpenApprovals(d.control.db);
    this.#grants = new Grants(d.control.db);
  }

  consumeGrant(sessionId: string, command: string, hash: string, idem: string, kind: GrantKind = "rule"): Effect.Effect<boolean> {
    return Effect.map(this.takeGrant(sessionId, command, hash, idem, kind), (id) => id !== undefined);
  }

  /** `consumeGrant`, answering the approval whose grant it consumed. */
  takeGrant(sessionId: string, command: string, hash: string, idem: string, kind: GrantKind = "rule"): Effect.Effect<string | undefined> {
    return Effect.sync(() => this.#grants.consume(sessionId, kind, command, hash, idem, this.#d.clock.now()));
  }

  restoreGrant(sessionId: string, idem: string, approvalId?: string, kind: GrantKind = "rule"): Effect.Effect<void> {
    return Effect.sync(() => void this.#grants.restore(sessionId, kind, idem, approvalId));
  }

  /** Wakes the waits on `id` (an answer was recorded). */
  notify(id: string): void {
    for (const wake of this.#waiters.get(id) ?? []) wake();
  }

  #outcome(id: string, now: number): WaitOutcome {
    const a = this.#d.store.approval(id);
    if (a === undefined) throw approvalNotFound(id);
    if (a.status === "answered") return a.decision ?? "deny";
    if (a.status === "expired" || (a.expiresAt <= now && !heldBudgetCard(a, this.#d.store.get(a.sessionId)))) return "expired";
    return "pending";
  }

  /** How many waits are running (tests). */
  get waiting(): number {
    return [...this.#waits.values()].reduce((n, x) => n + x, 0);
  }

  wait(id: string, timeoutMs: number, signal?: AbortSignal): Effect.Effect<WaitOutcome, FinError> {
    return Effect.tryPromise({
      // `interrupted` aborts when the fiber is interrupted (a client that went away).
      try: async (interrupted) => {
        const a = this.#d.store.approval(id);
        if (a === undefined) throw approvalNotFound(id);
        const waits = this.#waits.get(a.sessionId) ?? 0;
        if (waits >= MAX_WAITS_PER_SESSION) throw waitLimit(waits);
        this.#waits.set(a.sessionId, waits + 1);
        const stop = signal === undefined ? interrupted : AbortSignal.any([interrupted, signal]);
        try {
          return await this.#waitFor(id, timeoutMs, stop);
        } finally {
          const left = (this.#waits.get(a.sessionId) ?? 1) - 1;
          if (left <= 0) this.#waits.delete(a.sessionId);
          else this.#waits.set(a.sessionId, left);
        }
      },
      catch: toFinError,
    });
  }

  async #waitFor(id: string, timeoutMs: number, signal: AbortSignal): Promise<WaitOutcome> {
    const clock = this.#d.clock;
    const ms = Math.max(0, Math.min(timeoutMs, APPROVAL_WAIT_MAX));
    // Due by the injected clock, and in real time whatever that clock does: a wait never blocks past 90 s.
    const deadline = clock.now() + ms;
    const realDeadline = Date.now() + ms;
    for (;;) {
      const now = clock.now();
      const o = this.#outcome(id, now);
      if (o !== "pending" || now >= deadline || Date.now() >= realDeadline || signal.aborted) return o;
      await this.#sleep(id, Math.max(1, Math.min(WAIT_POLL_MS, deadline - now, realDeadline - Date.now())), signal);
    }
  }

  #sleep(id: string, ms: number, signal: AbortSignal): Promise<void> {
    return new Promise<void>((resolve) => {
      let set = this.#waiters.get(id);
      if (set === undefined) this.#waiters.set(id, (set = new Set()));
      const done = () => {
        clearTimeout(timer);
        signal.removeEventListener("abort", done);
        set!.delete(done);
        if (set!.size === 0 && this.#waiters.get(id) === set) this.#waiters.delete(id);
        resolve();
      };
      const timer = setTimeout(done, ms);
      signal.addEventListener("abort", done, { once: true });
      set.add(done);
    });
  }

  answer(id: string, decision: ApprovalDecision, by: Principal, remember?: RememberScope): Effect.Effect<Answered, FinError> {
    return answerCard(this.#d, id, decision, by, remember, (x) => this.notify(x));
  }

  ask(s: Session, kind: AskedKind, subject: Subject, hash: string): Effect.Effect<AskResult, FinError> {
    return askCard(this.#d, this.#open, s, kind, subject, hash);
  }
}

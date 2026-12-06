// Opening a card (sub-project 7B Task 4, Decisions 8 and 9; spec §7.3 and §1.7 item 4).
//
// - **Who.** The chain's `ask` branch (`ChainDeps.agentAsk`, `chain.ts`) hands an `ask` here for
//   an `agent` principal whose session has an active run (`running`/`waitingApproval`): a row
//   in `approvals` (`kind: rule`), and the call answers `APPROVAL_PENDING {approval}` (exit 8,
//   "wait, then repeat"). Every other principal keeps 5A's in-memory ask and
//   `APPROVAL_REQUIRED` (exit 7). **An agent credential with no session** (one a person minted
//   at the console) keeps 5A's too: there is no session to hold a card, wait on it or be
//   answered for, so the request is not carried out and nothing holds it: the answer's fix says so, and for `default.plugin-egress` names the plugin's tick (`chain/fixes.ts` `approvalRequired`). So does
//   a session with no run to wait in (idle or interrupted: nothing of it is calling); the
//   session machine would expire such a card at once.
// - **One identical ask, one card; quotas.** In one `ControlStore.tx`: an open, not yet due
//   approval of the same `(sessionId, kind, command, argsHash)` is answered again (no new row,
//   no new node); else at most 16 open per session and 256 per server (`store-approvals.ts`
//   counts the kinds agents open), past either `APPROVAL_LIMIT {open, limit, scope}` (exit 4),
//   never dropping an older card a person may be reading; else the row (30 minutes) through
//   `AgentStore.openApproval`, which moves the session to `waitingApproval`. A run that ended
//   (or was interrupted) after `agentAsk` looked leaves the card expired at once: the
//   transaction is rolled back and the call keeps 5A's ask, so `APPROVAL_PENDING` only ever
//   names an open card. A branch that cannot be resolved fails the call (no card without it).
// - **Node and journal.** A new card becomes an `approval` node in the active run and an
//   `approvalOpened` watch item (`Runtime.approvalOpened`; a `plugin` card's node carries its
//   `cost`); the journal's `agent.approval` (meta `kind`, `rule` or `plugin`) is written when it
//   is answered or expires, as 7A's budget card is.
import { type Approval, type FinError, isAgentSession, type Session } from "@finisher/contracts";
import { Effect } from "effect";
import type { AgentAsk } from "../../chain/chain.ts";
import { approvalPending } from "../../chain/fixes.ts";
import { finError, toFinError } from "../../errors.ts";
import type { AskedKind, OpenApprovals } from "../store-approvals.ts";
import { type CardAsk, cardOf, isPluginCard, type Subject } from "./cards.ts";
import type { Approvals, ApprovalsDeps } from "./index.ts";

/** How long a person has to answer a rule or provider card (spec §7.3). */
export const RULE_APPROVAL_TTL_MS = 30 * 60_000;
/** Open cards one session may have, and the server (5A's numbers, refused past them). */
export const MAX_OPEN_PER_SESSION = 16;
export const MAX_OPEN_PER_SERVER = 256;

export interface Asked {
  readonly id: string;
  readonly approval: Approval;
  /** True when an identical open card answered (no new row). */
  readonly reused: boolean;
}

/** `undefined`: the session's run ended before the card was written; nothing was kept. */
export type AskResult = Asked | undefined;

/** `APPROVAL_LIMIT {open, limit, scope}` (exit 4): refused, the open cards stay as they are. */
export function approvalLimit(open: number, limit: number, scope: "session" | "server"): FinError {
  return finError(
    "APPROVAL_LIMIT",
    scope === "session" ? `this session has ${open} approvals waiting for a person, its most` : `this server has ${open} approvals waiting for a person, its most`,
    { open, limit, scope },
    "Too many requests are waiting for a person's answer. Wait for some to be answered or to expire before asking for more.",
  );
}

/** Thrown inside the ask's transaction to roll it back: no run is left to wait on the card. */
const RUN_GONE = Symbol("runGone");

type AskDeps = Pick<ApprovalsDeps, "control" | "store" | "clock" | "opened">;

/**
 * `Approvals.ask` (module docs): the card, reused or new, and its node for a new one. A `plugin`
 * card's subject is the server's own (`pluginCardOf`): any other is a bug in its opener, never
 * stored.
 */
export function askCard(d: AskDeps, open: OpenApprovals, s: Session, kind: AskedKind, subject: Subject, hash: string): Effect.Effect<AskResult, FinError> {
  if (kind === "plugin" && !isPluginCard(subject, hash)) return Effect.die(new Error("a plugin card's subject and hash are written by pluginCardOf"));
  return Effect.flatMap(
    Effect.try({ try: () => askIn(d, open, s, kind, subject, hash), catch: toFinError }),
    (r): Effect.Effect<AskResult> => {
      if (r === undefined) return Effect.succeed(undefined);
      if (r.reused || d.opened === undefined) return Effect.succeed(r);
      const node = { approvalId: r.id, kind, status: "open", command: subject.command, rule: subject.rule, layer: subject.layer, text: subject.text, expiresAt: r.approval.expiresAt, ...(subject.cost === undefined ? {} : { cost: subject.cost }) };
      const opened = d.opened;
      return Effect.as(Effect.promise(async () => {
        try {
          await opened(r.session, r.approval, node);
        } catch {
          // The card is in `control.db`; its node is for display only.
        }
      }), r);
    },
  );
}

function askIn(d: AskDeps, open: OpenApprovals, s: Session, kind: AskedKind, subject: Subject, hash: string): (Asked & { session: Session }) | undefined {
  try {
    return d.control.tx(() => askTx(d, open, s, kind, subject, hash));
  } catch (e) {
    if (e === RUN_GONE) return undefined;
    throw e;
  }
}

function askTx(d: AskDeps, open: OpenApprovals, s: Session, kind: AskedKind, subject: Subject, hash: string): Asked & { session: Session } {
  const now = d.clock.now();
  const same = open.matching(s.id, kind, subject.command, hash, now);
  if (same !== undefined) return { id: same, approval: d.store.approval(same)!, reused: true, session: s };
  const mine = open.ofSession(s.id, now);
  if (mine >= MAX_OPEN_PER_SESSION) throw approvalLimit(mine, MAX_OPEN_PER_SESSION, "session");
  const all = open.all(now);
  if (all >= MAX_OPEN_PER_SERVER) throw approvalLimit(all, MAX_OPEN_PER_SERVER, "server");
  const { approval, session } = d.store.openApproval({ sessionId: s.id, kind, subject, argsHash: hash, expiresAt: now + RULE_APPROVAL_TTL_MS });
  // The run ended (or was interrupted) since `agentAsk` looked: the card was expired at once. Roll back.
  if (approval.status !== "open" || session.status !== "waitingApproval") throw RUN_GONE;
  return { id: approval.id, approval, reused: false, session };
}

/** What the port reads of sessions (`AgentStore` is one). */
export interface AskSessions {
  get(sessionId: string): Session | undefined;
  activeRun(sessionId: string): string | null;
}

/**
 * The chain's `agentAsk` port (Decision 8): a rule `ask` of an agent session with an active run
 * becomes a durable card and `APPROVAL_PENDING`; anything else (`undefined`) keeps 5A's ask.
 */
export function agentAsk(approvals: Pick<Approvals, "ask">, sessions: AskSessions, key: Buffer): AgentAsk {
  return (input) =>
    Effect.gen(function* () {
      const { principal, ask } = input;
      if (!isAgentSession(principal) || ask.command === undefined || ask.rule === undefined || ask.layer === undefined) return undefined;
      const s = sessions.get(principal.id);
      if (s === undefined || sessions.activeRun(s.id) === null) return undefined;
      const card: CardAsk = { ...ask, command: ask.command, rule: ask.rule, layer: ask.layer };
      const { subject, hash } = yield* cardOf(input, card, key);
      const asked = yield* approvals.ask(s, "rule", subject, hash);
      return asked === undefined ? undefined : approvalPending(input.tag, asked.approval, ask.command, asked.reused);
    });
}

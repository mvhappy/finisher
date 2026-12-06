// The server's `plugin` card for an agent's call that leaves the machine or spends (sub-project
// 8G Task 5, Decision 5, OD3; agent spec §7.3; fc §3.11, pl §9.2 step 1): what 8L's publish and
// 8G's paid calls run before they send anything.
//
// - **Who.** A person's call needs no card (pl §9.2 step 1: `{kind: "person"}`; OD1: `fin gen
//   run` is confirmed by `--max-cost` or a yes, never a card): `console` and `device` when
//   `personPresent` holds, and `fin` (`local`, `human: false` because a script may run it) when
//   it carries the owner's subject (`isPerson`, arch D53) and its origin is cleared: the
//   connection's peer process is no agent session's CLI's descendant (AM-Q6). A person's key used
//   from an agent's process (an agent that read `console.key` or `local.key`), a call with no
//   origin to ask (outside the chain), or a subject-less `local` principal of the server's own
//   (`hooks/credential.ts`, `media/refresh-op.ts`) is no person: fail closed, since a paid RPC is
//   not human-only and the chain's own origin check never ran for it. An agent session's call
//   consumes a one-time grant of exactly its card (`(sessionId, kind, command, argsHash)`,
//   `pluginCardOf`) when a person allowed one, and goes ahead (`{kind: "granted", approval,
//   undo}`: run `undo` when the call fails before it sent or spent anything, so the same call can
//   use the grant again). Else, in a run, it opens the card (or answers the identical open one)
//   and fails `APPROVAL_PENDING` (exit 8, wait and repeat). **Anyone else** (no person as above,
//   an agent credential with no session, minted at the console, a session with no run to wait
//   in, an MCP client, a plugin principal) fails `APPROVAL_REQUIRED` (exit 7) and nothing holds
//   the request: no card could be answered for it.
// - **Audit.** Like the chain's ask stage (`chain.ts` `deny`), less its `transport`, which a
//   handler does not know: an `auth.denied` row per refusal, `pending` with the card's id for
//   `APPROVAL_PENDING` (one row per card), `denied` for `APPROVAL_REQUIRED`; details `{rpc, rule:
//   "ask", approval?}` only (never the plugin, the arguments or the cost). An `APPROVAL_LIMIT` is
//   the quotas' (`ask.ts`), audited the same.
// - **Order.** The card is written (and a bad one refused, a bug in its opener) before anything
//   else, a person's call included, so an opener's bug shows in every caller's tests.
// - **Journal.** The card's answer or expiry is `agent.approval` with `kind: plugin`, written by
//   the runtime as every card's (`Runtime.approve`).
import { type FinError, isAgentSession, isLocalCli, isPerson, type Principal } from "@finisher/contracts";
import { Effect } from "effect";
import { approvalPending } from "../../chain/fixes.ts";
import type { AuditInput } from "../../control/audit.ts";
import { ulid } from "../../control/ulid.ts";
import type { AgentProcess } from "../../chain/authorize.ts";
import { finError } from "../../errors.ts";
import { personPresent } from "../../principal.ts";
import type { AskSessions } from "./ask.ts";
import { type PluginCard, pluginCardOf } from "./cards.ts";
import type { AgentApprovals } from "./index.ts";

/**
 * Whether `p`'s own call needs no card (module docs; L2 decision 2026-12-06): a present person
 * (`personPresent`: `console`, `device`), or `fin` (`local`) carrying the owner's subject from a
 * cleared origin. No origin to ask is no person (fail closed), and the origin is asked once.
 */
// person-check: `local` is `human: false` (scripts run `fin`), so its person is its subject and its cleared origin (AM-Q6)
export function personCalls(p: Principal, origin: AgentProcess | undefined): boolean {
  if (origin === undefined) return false;
  const from = origin();
  const asked: AgentProcess = () => from;
  return personPresent(p, asked) || (isLocalCli(p) && isPerson(p) && from === undefined);
}

export interface PluginAskDeps {
  readonly approvals: Pick<AgentApprovals, "ask" | "takeGrant" | "restoreGrant">;
  readonly sessions: AskSessions;
  /** The server's approval key (`approvalKey`). */
  readonly key: Buffer;
  readonly audit?: { append(e: AuditInput): void };
}

/** What `askPlugin` lets through: a person's call, or an agent's call a person allowed (its grant consumed). */
export type PluginApproval =
  | { readonly kind: "person" }
  | { readonly kind: "granted"; readonly approval: string; readonly undo: Effect.Effect<void> };

/** `APPROVAL_REQUIRED` for a call no card can hold (module docs). */
function noCard(c: PluginCard): FinError {
  return finError(
    "APPROVAL_REQUIRED",
    `${c.rpc} waits for a person's approval: ${c.reason ?? `${c.command} asks a person every time`}`,
    { tag: c.rpc, approvalId: ulid(), reason: c.reason ?? "pluginCard" },
    "No approval card holds this request: only an agent session in a run can hold one. It was not carried out, and retrying does not change that. A person can run it themselves.",
  );
}

/**
 * The `plugin` card's decision for `principal`'s call (module docs). `origin` is the chain's
 * (`ChainOptions.origin`, as `askerOf` reads it); `idem` the call's idempotency key
 * (`grant-port.ts` `idemOf`), recorded with the grant it consumes.
 */
export function askPlugin(d: PluginAskDeps, principal: Principal, origin: AgentProcess | undefined, card: PluginCard, idem: string): Effect.Effect<PluginApproval, FinError> {
  const audited = (e: FinError): Effect.Effect<never, FinError> => {
    const approval = e.code === "APPROVAL_PENDING" ? (e.details as { approval?: unknown }).approval : undefined;
    d.audit?.append({
      kind: "auth.denied",
      principal: { kind: principal.kind, id: principal.id },
      outcome: e.code === "APPROVAL_PENDING" ? "pending" : "denied",
      code: e.code,
      details: { rpc: card.rpc, rule: "ask", ...(typeof approval === "string" ? { approval } : {}) },
    });
    return Effect.fail(e);
  };
  return Effect.gen(function* () {
    const { subject, hash } = yield* Effect.try({ try: () => pluginCardOf(card, d.key), catch: (e) => e }).pipe(Effect.orDie);
    if (personCalls(principal, origin)) return { kind: "person" } as const;
    const s = isAgentSession(principal) ? d.sessions.get(principal.id) : undefined;
    if (s === undefined) return yield* audited(noCard(card));
    const granted = yield* d.approvals.takeGrant(s.id, card.command, hash, idem, "plugin");
    if (granted !== undefined) return { kind: "granted", approval: granted, undo: d.approvals.restoreGrant(s.id, idem, granted, "plugin") } as const;
    if (d.sessions.activeRun(s.id) === null) return yield* audited(noCard(card));
    const asked = yield* Effect.catch(d.approvals.ask(s, "plugin", subject, hash), audited);
    if (asked === undefined) return yield* audited(noCard(card));
    return yield* audited(approvalPending(card.rpc, asked.approval, card.command, asked.reused));
  });
}

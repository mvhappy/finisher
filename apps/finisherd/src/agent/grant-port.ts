// One-time grants and lift records for `commandRules` (sub-project 7B Task 5, Decision 10; #747),
// over the cards `approvals/` writes: a grant is looked up by the hash of the card the same ask
// would write (`cardOf`), so it covers exactly what the card showed.
import { type FinError, isAgentSession } from "@finisher/contracts";
import { Effect } from "effect";
import type { Ask, PolicyInput } from "../chain/policy.ts";
import { ulid } from "../control/ulid.ts";
import { actorFor } from "../diagnostics.ts";
import { type AgentApprovals, type AskSessions, type CardAsk, cardOf } from "./approvals/index.ts";

const plain = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === "object" && !Array.isArray(v);

/**
 * The idempotency key a grant is consumed for (module docs, Decision 10): the payload's
 * `idemKey` (`jobs.submit`, `--idem-key`), else the write's `txId` (`--idem-key`, or `FIN_CALL`
 * under `FIN_CALL_IDEM=1`), else the call's `FIN_CALL`, else a fresh id.
 */
export function idemOf(input: Pick<PolicyInput, "payload" | "principal" | "headers">): string {
  const p = plain(input.payload) ? input.payload : {};
  const tx = plain(p.tx) ? p.tx : {};
  const key = typeof p.idemKey === "string" && p.idemKey !== "" ? p.idemKey : undefined;
  const txId = typeof p.txId === "string" ? p.txId : typeof tx.txId === "string" ? tx.txId : undefined;
  return key ?? txId ?? actorFor(input.principal, input.headers).actor.call ?? `grant:${ulid()}`;
}

/** The decision record of a chain call a remembered allow let through (#747): `liftPort`. */
export type LiftPort = (input: PolicyInput, lift: Required<Pick<Ask, "command" | "rule" | "layer">>) => Effect.Effect<void>;

/** A grant consumed for a call: how to give it back, and the approval it answered (`EgressBasis` `approval`). */
export interface Granted {
  readonly undo: Effect.Effect<void>;
  readonly approval?: string;
}

/** What `commandRules` asks of grants: one consumed for this call (its card's hash, `cardOf`), and how to give it back. */
export type GrantPort = (input: PolicyInput, ask: CardAsk) => Effect.Effect<Granted | undefined, FinError>;

/**
 * The one-time grants for `commandRules` (Decision 10): an agent session's `ask` consumes a
 * matching `allow` answer, if there is one, before the handler; the answer is the effect that
 * restores it and the approval's id (`undefined`: no grant, the call asks). `afterConsume` is a test's crash point.
 */
export function grantPort(approvals: Pick<AgentApprovals, "takeGrant" | "restoreGrant">, sessions: Pick<AskSessions, "get">, key: Buffer, afterConsume?: (sessionId: string, idem: string) => Promise<void>): GrantPort {
  return (input, ask) =>
    Effect.gen(function* () {
      if (!isAgentSession(input.principal)) return undefined;
      const s = sessions.get(input.principal.id);
      if (s === undefined) return undefined;
      const { hash } = yield* cardOf(input, ask, key);
      const idem = idemOf(input);
      const id = yield* approvals.takeGrant(s.id, ask.command, hash, idem);
      if (id === undefined) return undefined;
      if (afterConsume !== undefined) yield* Effect.promise(() => afterConsume(s.id, idem));
      return { undo: approvals.restoreGrant(s.id, idem, id), approval: id };
    });
}

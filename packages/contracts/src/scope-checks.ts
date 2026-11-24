// What a call needs, read from the rules of `scopes.ts` (`RPC_SCOPES`): its scopes (its rule's
// own and its escalations), whether it writes through the store's guard, and whether a person
// must confirm it. Split from `scopes.ts`, which keeps the vocabulary and the rules.
import type { PrincipalKind } from "./auth.ts";
import { type FinRpcTag, HUMAN_ONLY, RPC_SCOPES, type RpcRule, type RuleFacts, type Scope } from "./scopes.ts";

/** The RPCs that write through the store's guard: exactly the rules with `writes`. */
export const WRITE_RPCS: ReadonlySet<FinRpcTag> = new Set(
  (Object.keys(RPC_SCOPES) as FinRpcTag[]).filter((t) => (RPC_SCOPES[t] as RpcRule).writes !== undefined),
);

/** The RPCs that change a branch's state without a record through the guard: exactly the rules with `targets`. */
export const TARGET_RPCS: ReadonlySet<FinRpcTag> = new Set(
  (Object.keys(RPC_SCOPES) as FinRpcTag[]).filter((t) => (RPC_SCOPES[t] as RpcRule).targets !== undefined),
);

/** `tag`'s rule with its types erased. */
export function ruleOf(tag: FinRpcTag): RpcRule {
  return RPC_SCOPES[tag] as RpcRule;
}

/** The scopes `tag` needs before any escalation (its rule's own). */
export function baseScopes(tag: FinRpcTag): ReadonlyArray<Scope> {
  return ruleOf(tag).scopes;
}

/** The scopes `tag` needs beyond its own for `payload` and the resolved `facts`. */
export function escalatedScopes(tag: FinRpcTag, payload: unknown, facts: RuleFacts = {}): ReadonlyArray<Scope> {
  const r = ruleOf(tag);
  const more = [...(r.escalate?.(payload as never, facts) ?? []), ...(facts.reopens === true ? (["project.write"] as const) : [])];
  return [...new Set(more)].filter((s) => !r.scopes.includes(s));
}

/** The rule's opt-out for `payload`: its `unconfirmedIf` when that answers, else its `unconfirmed`. */
export function optOutOf(tag: FinRpcTag, payload: unknown): "readOnly" | "service" | undefined {
  const r = ruleOf(tag);
  return r.unconfirmedIf?.(payload as never) ?? r.unconfirmed;
}

/**
 * Whether a call must carry its connection's typed code (`console.challenge`):
 * - a `console` principal's, when it needs a human-only scope and its rule does not opt out
 *   (`unconfirmed`, or `unconfirmedIf` for this payload; 5A Decision 30, review of Task 7 L2);
 * - a `device`'s, only for the rules a service manager calls without a terminal
 *   (`unconfirmed: "service"`: `server.stop`; owner decision of 2026-11-08, narrowing 5B
 *   Decision 22): a person in the app confirms stopping the server, and nothing else;
 * - a non-human's never (it holds no human-only scope); a human kind this code does not know is
 *   held to the console's rule, so a new kind fails closed.
 * `principal` defaults to the console.
 */
export function needsConfirmation(
  tag: FinRpcTag,
  payload: unknown,
  facts: RuleFacts = {},
  principal: { readonly kind: PrincipalKind; readonly human: boolean } = { kind: "console", human: true },
): boolean {
  if (!principal.human) return false;
  if (principal.kind === "device") return ruleOf(tag).unconfirmed === "service";
  return optOutOf(tag, payload) === undefined && requiredScopes(tag, payload, facts).some((s) => HUMAN_ONLY.has(s));
}

/** Every scope `tag` needs for `payload`, given the resolved `facts`. */
export function requiredScopes(tag: FinRpcTag, payload: unknown, facts: RuleFacts = {}): ReadonlyArray<Scope> {
  return [...new Set([...baseScopes(tag), ...escalatedScopes(tag, payload, facts)])];
}

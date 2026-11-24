// Who tags a session `eval` (plan 7H Task 6, Decision 12; spec 7 §14 as built): only a person at
// the server (`console`, `local`). Checked at the chain's stage 4 (`reach.ts`'s
// `agentChainHooks().authorize`), before the policy stage, so a refused tag never reaches a rule's
// `ask` (no card, whose subject would carry it, no approval that could enter the training trace);
// the start handler (`rpc.ts`) checks it again for a chain without the agent hooks.
import type { FinError, Principal } from "@finisher/contracts";
import { finError } from "../errors.ts";

/** An allow-list, so `agent`, `device` and any later kind are refused. A kind check until arch D53's predicates. */
export const EVAL_TAGGERS: ReadonlySet<Principal["kind"]> = new Set(["console", "local"]);

export function evalTagRefusal(p: Principal): FinError | undefined {
  if (EVAL_TAGGERS.has(p.kind)) return undefined;
  return finError("SCOPE_DENIED", "only a person at the server tags an eval session", { tag: "agent.session.start", scopes: [], principal: p.kind, reason: "evalTag" }, "start it from the console without eval");
}

/** `agent.session.start` with an `eval` tag from a principal that may not set it. */
export function evalTagRefused(tag: string, p: Principal, payload: unknown): FinError | undefined {
  if (tag !== "agent.session.start" || (payload as { eval?: unknown } | null)?.eval === undefined) return undefined;
  return evalTagRefusal(p);
}

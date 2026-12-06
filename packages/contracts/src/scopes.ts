// The closed scope vocabulary (spec §4.5, plan 5A Decision 18), every RPC's rule (`RPC_SCOPES`:
// its scopes, all required; its resolvers; its escalations; the payload fields naming the
// branch it writes) and the human-only scopes (spec §4.6). Defaults per principal kind are
// `defaultScopes` in `auth.ts` (Decision 20); what a call needs, read from the rules, is
// `scope-checks.ts`.
import type { Rpc, RpcGroup } from "effect/rpc";
import type { RuleWho } from "./principal-is.ts";
import type { BranchField, ResolverName, RuleFacts, RuleFor } from "./rpc/rule.ts";
import type { Scope } from "./scope-names.ts";
import type { FinRpcs } from "./rpc.ts";
import { FEATURE_RULES } from "./generated/rpc-index.ts";

export { HUMAN_ONLY, NEVER_SESSION_SCOPES, SCOPES, ScopeSchema } from "./scope-names.ts";
export type { Scope } from "./scope-names.ts";
export type { BranchField, ResolverName, RuleFacts, RuleFor, RulesFor } from "./rpc/rule.ts";

export type FinRpcTag = RpcGroup.Rpcs<typeof FinRpcs>["_tag"];

/** The rule of RPC `T` (`RuleFor` over the contract's RPC of that tag). */
export type RuleOf<T extends FinRpcTag> = RuleFor<Rpc.ExtractTag<RpcGroup.Rpcs<typeof FinRpcs>, T>>;

/** The decoded payload of RPC `T`. */
export type PayloadOf<T extends FinRpcTag> = Rpc.Payload<Rpc.ExtractTag<RpcGroup.Rpcs<typeof FinRpcs>, T>>;

/** A rule with its RPC's types erased, as the chain reads it. */
export interface RpcRule {
  readonly scopes: ReadonlyArray<Scope>;
  readonly resolve?: ReadonlyArray<ResolverName>;
  readonly escalate?: (payload: never, facts: RuleFacts) => ReadonlyArray<Scope>;
  readonly writes?: ReadonlyArray<string>;
  readonly targets?: ReadonlyArray<string>;
  readonly limitsOnly?: true;
  readonly branchDefault?: "main";
  readonly branchFields?: ReadonlyArray<BranchField>;
  readonly protectedNeeds?: Scope;
  readonly author?: string;
  readonly unconfirmed?: "readOnly" | "service";
  readonly unconfirmedIf?: (payload: never) => "readOnly" | "service" | undefined;
  readonly only?: RuleWho;
  readonly personal?: (payload: never) => boolean;
  readonly deviceOnly?: (payload: never) => boolean;
  readonly allProjects?: (payload: never) => boolean;
}

/**
 * Every RPC's rule (spec §4.5 and §4.8); the mapped type makes a missing RPC a type error and
 * types each escalation by its RPC's payload; `scopes.test.ts` compares the keys with `FinRpcs`
 * and the writers with `WRITE_RPCS`.
 */
export const RPC_SCOPES: { readonly [T in FinRpcTag]: RuleOf<T> } = {
  // The contract's feature modules' rules (`rpc/<feature>.ts`, #230).
  ...FEATURE_RULES,
};

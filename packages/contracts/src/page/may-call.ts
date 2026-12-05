// The page's `mayCall` (arch D53; sp9 spec §4.2: what is shown or enabled is asked of `mayCall`,
// and the server still decides). It answers as the server's does (`../scope-checks.ts`), which
// loads `effect` through the rules' schemas and so cannot be the page's: this one reads the
// generated rules (`generated/rules.ts`: each rule's scopes, who it admits, and its functions as
// the server's own text). scripts/page-may-call.test.mjs holds the two against each other for
// every rule.
//
// A hint for the interface only: like the server's it cannot see the chain's later checks (reach,
// command rules, a parent's own children, whether a person is present), and without `facts` it
// misses the escalations that read what the server resolves (a protected target, a job's owner).
import type { RpcPayloads, RpcTag } from "./generated/rpc.ts";
import { HUMAN_ONLY, RPC_RULES, RULE_WHO, type PageRule, type RuleFacts, type Scope } from "./generated/rules.ts";

/** Who asks: a principal as `auth.prove` answers it. A kind or a scope this build does not know is held, and admitted nowhere. */
export interface PagePrincipal {
  readonly kind: string;
  readonly human: boolean;
  readonly scopes: ReadonlyArray<string>;
}

/** `tag`'s rule with its payload type erased, as these functions read it. */
const ruleOf = (tag: RpcTag): PageRule<RpcTag> => RPC_RULES[tag] as PageRule<RpcTag>;

/** Whether one of `kinds` is the asker's: the page's form of the rule predicates (`RULE_WHO[name].test`). */
const admits = (kinds: ReadonlyArray<string>, asker: { readonly kind: string }): boolean => kinds.includes(asker.kind);

/** Every scope `tag` needs for `payload`, given the resolved `facts`: its rule's own, then its escalations. */
export function requiredScopes<T extends RpcTag>(tag: T, payload: Partial<RpcPayloads[T]> = {}, facts: RuleFacts = {}): ReadonlyArray<Scope> {
  const rule = ruleOf(tag);
  const more: ReadonlyArray<Scope> = [...(rule.escalate?.(payload as never, facts) ?? []), ...(facts.reopens === true ? (["project.write"] as const) : [])];
  return [...new Set([...rule.scopes, ...more])];
}

/**
 * Whether `principal` may call `tag` with `payload`, in the server's order: who the rule admits
 * (`only`); a device-only payload from any other principal; a human-only scope needs a human;
 * every scope the call needs held.
 */
export function mayCall<T extends RpcTag>(principal: PagePrincipal, tag: T, payload: Partial<RpcPayloads[T]> = {}, facts: RuleFacts = {}): boolean {
  const rule = ruleOf(tag);
  if (rule.only !== undefined && !admits(RULE_WHO[rule.only], principal)) return false;
  if (!admits(RULE_WHO.pairedDevices, principal) && rule.deviceOnly?.(payload as never) === true) return false;
  const required = requiredScopes(tag, payload, facts);
  // person-check: a client's view: not a person at all; the server's chain asks presence
  if (!principal.human && required.some((scope) => HUMAN_ONLY.has(scope))) return false;
  return required.every((scope) => principal.scopes.includes(scope));
}

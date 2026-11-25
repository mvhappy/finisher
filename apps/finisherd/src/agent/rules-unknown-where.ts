// `where` conditions this server cannot evaluate yet (#185, decision 2026-11-25; spec §7.2): only
// `costOver`, which has no per-call cost estimate to compare with. Never a silent fail-open:
//
// - **Written** (`agent.rules.add`): refused, `INVALID_REQUEST {field: where.costOver, reason:
//   notSupported}`; the console has no `--cost-over` and names it when given (`console-rules.ts`).
// - **Read** (the managed and user settings, a project's `finisher.rules.json`, a role file, a
//   stored row): kept, never dropped, and failing closed (`rules.ts` `holds`): a `deny` or `ask`
//   applies as if its cost condition held (its other conditions still decide); an `allow` never
//   fires (an allow decides nothing, and an explicit managed allow with it lifts no gc ask,
//   `rules-gc.ts`). `finisher.remembered.json` skips any `where` already (`notExact`).
// - **Said:** `agent.rules.list` flags the rule `unknownWhere: [costOver]`, the console line and the
//   `project trust` prompt say what it does, and the server's start logs each one of its managed,
//   user, local and role layers (`unknownWhereWarnings`).
//
// It goes live when commands, plugin commands included, can declare a cost.
import type { Rule, RuleWhere } from "@finisher/contracts";
import { finError } from "../errors.ts";
import type { Role } from "./roles.ts";
import type { RuleStore } from "./rule-store.ts";
import { managedRules, userRules } from "./trust.ts";

export type UnknownWhere = "costOver";

const WHY = "no per-call cost estimate yet";
const FIX = `leave costOver out: Finisher has ${WHY} to compare it with (a session's money budget caps its spend)`;

/** The conditions of `where` this server cannot evaluate (module docs); none: undefined. */
export function unknownWhereOf(where: RuleWhere | undefined): readonly UnknownWhere[] | undefined {
  return where?.costOver === undefined ? undefined : ["costOver"];
}

/** What a rule with an unknown condition does here: a deny or an ask applies to every call it names, an allow never. */
export const unknownWhereEffect = (effect: Rule["effect"]): string => `${WHY}, ${effect === "allow" ? "never applies" : "applies to every call"}`;

/** Refuses a `where` naming a condition this server cannot evaluate (the write paths, module docs). */
export function refuseUnknownWhere(where: RuleWhere | undefined): void {
  if (unknownWhereOf(where) !== undefined) throw finError("INVALID_REQUEST", `where.costOver is not supported: ${WHY}`, { field: "where.costOver", reason: "notSupported" }, FIX);
}

/** The console's refusal of `--cost-over` (module docs). */
export const COST_OVER_FLAG = `--cost-over is not supported: ${FIX}`;

/** One log line per rule naming an unknown condition (the server's start, module docs). */
export function unknownWhereWarnings(rules: readonly Rule[]): string[] {
  return rules.flatMap((r) => (unknownWhereOf(r.where) === undefined ? [] : [`agent rules: ${r.layer} rule ${JSON.stringify(r.id)} (${r.source}) names where.costOver: ${unknownWhereEffect(r.effect)}`]));
}

/** The start's lines: the server's own layers (managed, local, user, role); a project's file is said when listed and trusted. */
export function startUnknownWhere(serverData: string, store: Pick<RuleStore, "all">, roles: ReadonlyMap<string, Role>): string[] {
  try {
    return unknownWhereWarnings([...managedRules(serverData), ...store.all(), ...userRules(serverData), ...[...roles.values()].flatMap((r) => r.rules)]);
  } catch (e) {
    return [`agent rules: the rules could not be read for where.costOver: ${e instanceof Error ? e.message : String(e)}`];
  }
}

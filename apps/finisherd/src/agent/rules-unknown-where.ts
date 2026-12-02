// `where` conditions this server cannot evaluate yet (#185, decision 2026-11-25; spec §7.2): only
// `costOver`, which has no per-call cost estimate to compare with. Never a silent fail-open:
//
// - **Written** (`agent.rules.add`): refused, `INVALID_REQUEST {field: where.costOver, reason:
//   notSupported}`, at the chain's stage 4 (`ChainHooks.validate`, `reach.ts`), after the scope
//   checks and before the policy stage and the challenge, so a client is never asked to confirm a
//   call that cannot go ahead and no code is used up (the handler checks it again). The console has
//   no `--cost-over` and names it when given (`console-rules.ts`). A role file (bundled source)
//   naming it is `ROLE_INVALID` (reason `notSupported`, `fin_plugin_api::definitions`, 8J Task 7):
//   the server does not start, and a pack holding one does not install.
// - **Read** (the managed and user settings, a project's `finisher.rules.json`, a stored row): kept,
//   never dropped, and failing closed (`rules.ts` `holds`): a `deny` or `ask` applies as if its cost
//   condition held (its other conditions still decide); an `allow` never fires (an allow decides
//   nothing, and an explicit managed allow with it lifts no gc ask, `rules-gc.ts`).
//   `finisher.remembered.json` skips any `where` already (`notExact`).
// - **Said:** `agent.rules.list` flags the rule `unknownWhere: [costOver]`, the console line and the
//   `project trust` prompt say what it does, and the server logs each such rule once per load
//   (`UnknownWhereLog`, kept by `LayeredRules`): at start for its managed, local and user layers, and
//   whenever a call's layers bring one it has not said in that form (a settings or project file
//   edited after start, a trusted project's file), never once per call.
//
// It goes live when commands, plugin commands included, can declare a cost.
import type { FinError, FinRpcTag, Rule, RuleWhere } from "@finisher/contracts";
import { finError } from "../errors.ts";

export type UnknownWhere = "costOver";

const WHY = "no per-call cost estimate yet";
const FIX = `leave costOver out: Finisher has ${WHY} to compare it with (a session's money budget caps its spend)`;

/** The conditions of `where` this server cannot evaluate (module docs); none: undefined. */
export function unknownWhereOf(where: RuleWhere | undefined): readonly UnknownWhere[] | undefined {
  return where?.costOver === undefined ? undefined : ["costOver"];
}

/** What a rule with an unknown condition does here: a deny or an ask applies to every call it names, an allow never. */
export const unknownWhereEffect = (effect: Rule["effect"]): string => `${WHY}, ${effect === "allow" ? "never applies" : "applies to every call"}`;

/** The write paths' refusal of a `where` naming a condition this server cannot evaluate (module docs); none: undefined. */
export function unknownWhereRefusal(where: RuleWhere | undefined): FinError | undefined {
  return unknownWhereOf(where) === undefined ? undefined : finError("INVALID_REQUEST", `where.costOver is not supported: ${WHY}`, { field: "where.costOver", reason: "notSupported" }, FIX);
}

/** As `unknownWhereRefusal`, thrown (the handler's own check). */
export function refuseUnknownWhere(where: RuleWhere | undefined): void {
  const refused = unknownWhereRefusal(where);
  if (refused !== undefined) throw refused;
}

/** The chain's stage-4 refusal (`ChainHooks.validate`): an `agent.rules.add` naming `costOver`, before any challenge. */
export function rulesAddRefusal(tag: FinRpcTag, payload: unknown): FinError | undefined {
  if (tag !== "agent.rules.add" || payload === null || typeof payload !== "object") return undefined;
  return unknownWhereRefusal((payload as { where?: RuleWhere }).where);
}

/** The console's refusal of `--cost-over` (module docs). */
export const COST_OVER_FLAG = `--cost-over is not supported: ${FIX}`;

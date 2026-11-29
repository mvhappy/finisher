// "Agents may call this plugin unasked" (8J Task 2, Decision 4; plugins-first-class §14.0 answer
// 10, §6.3 M5): a per-plugin record in `control.db` (`plugins.agentsUnasked`), set by a person
// and never by a source branch (Decision P2). `default.plugin-egress` (Task 4) asks for an agent's
// call into a plugin holding `net` or `secrets` unless this record is `true`.
//
// The record is written in an install's transaction from the plan (`agentAccess`, fin-registry's
// `plan/agents.rs`, which also decides whether an update widens what agents could reach unasked):
//   - the plan does not offer it (neither `net` nor `secrets`): NULL, and a tick is refused;
//   - the person answered (`accept.agentsUnasked`): that answer;
//   - nothing was installed: ask, except a bundled install, which is preset to unasked;
//   - an update (a bundled replacement too) keeps the installed record unless the plan resets it.
// A developer plugin (`fin plugin dev`) is asked about; `plugin.agents.set` is the person's change.
import type { FinError, InstalledRow } from "@finisher/contracts";
import type { InstallPlan } from "@finisher/core-types";
import { finError } from "../errors.ts";

/** What an install or a person's change did to the record, for the `plugin.agents` audit row. */
export interface AgentsChange {
  readonly unasked: boolean;
  /** A widening update set a person's unasked to ask. */
  readonly reset?: true;
  /** An update dropping `net` and `secrets` cleared a person's unasked: the question is gone. */
  readonly dropped?: true;
}

/** Whether `permissions` hold `net` or `secrets`, the grants that can send data out. */
export const holdsEgress = (permissions: ReadonlyArray<{ readonly perm: string }>): boolean => permissions.some((p) => p.perm === "net" || p.perm === "secrets");

const notOffered = (field: string, id: string) =>
  finError("INVALID_REQUEST", `${id} holds neither net nor secrets, so there is no "agents may call this plugin unasked" to set`, { field, reason: "notOffered" }, "Leave it out: agents are not asked before calling this plugin.");

/** The installed row a plan replaces, as the record sees it. */
export interface AgentsPrior {
  /** Whether a row was installed (a bundled rebuild's row is deleted before its plan is placed). */
  readonly exists: boolean;
  readonly unasked?: boolean | undefined;
}

/**
 * The record an install of `plan` writes, and the change to audit; `notOffered` when the person
 * answered a question the plan does not ask.
 */
export function agentsRecord(plan: InstallPlan, answer: boolean | undefined, prior: AgentsPrior, bundled: boolean): { value: boolean | null; change?: AgentsChange } | FinError {
  if (plan.agentAccess?.offered !== true) {
    if (answer !== undefined) return notOffered("accept.agentsUnasked", plan.plugin.id);
    // A cleared unasked is audited (8J Task 2 review): agents stop calling it unasked, as on a reset.
    return prior.exists && prior.unasked === true ? { value: null, change: { unasked: false, dropped: true } } : { value: null };
  }
  const reset = plan.agentAccess.reset === true;
  const value = answer ?? (!prior.exists ? bundled : prior.unasked === true && !reset);
  const was = prior.exists ? prior.unasked === true : false;
  // Ask is the default: only a record that is or was unasked is audited.
  if (!value && !was) return { value };
  if (value === was && prior.exists) return { value };
  return { value, change: { unasked: value, ...(reset && answer === undefined && was ? { reset: true as const } : {}) } };
}

/** The value a developer plugin's row takes: ask when it holds `net` or `secrets`. */
export const devAgentsUnasked = (permissions: ReadonlyArray<{ readonly perm: string }>): boolean | null => (holdsEgress(permissions) ? false : null);

/**
 * `plugin.agents.set`'s refusal for a plugin whose grants (canonical JSON, as `plugin_grants`
 * stores them) hold neither `net` nor `secrets`; `undefined` when it may be set. The grants decide,
 * not the column, so a row installed before the column existed can be set too.
 */
export const agentsSettable = (row: InstalledRow, grants: ReadonlyArray<string>): FinError | undefined =>
  holdsEgress(grants.map((g) => JSON.parse(g) as { perm: string })) ? undefined : notOffered("id", row.id);

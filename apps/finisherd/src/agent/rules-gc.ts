// The built-in managed ask on a workspace gc deletion (#731 (b), owner decision 2026-11-25):
// `workspace.gc` with a list (not a dry run, which keeps nothing), and `agent.session.delete
// {gcWorkspace: true}`, by any principal that is no person (`isPerson`: an agent session, a
// session-less agent credential, an MCP or plugin principal) asks a person first, whatever the
// role, local, project and user layers say. It is a `managed` rule (`builtin.workspace-gc`, never
// stored or listed), so no remembered allow lifts it (`RuleSet`: a managed ask never is) and a role,
// local, project or user `allow` never does (an allow lifts no ask). **Only an explicit managed
// `allow`** lifts it: a rule of the managed file whose command is exactly `workspace.gc` (or
// `rpc:workspace.gc`; a glob is not explicit), its `where` holding (never one naming `costOver`,
// which no call can be shown to meet: #185, `rules-unknown-where.ts`). For an agent principal a `deny`
// of any layer still wins and another layer's ask on the command still stands; an MCP or plugin
// principal sees no command rules (`commandRules`), only this ask and the managed allow that lifts it. The ask is the chain's: a running session's
// durable card (its arguments, and so its grant, the list), else `APPROVAL_REQUIRED`, as for any
// rule ask of a principal with no active run (`approvals.ts` `agentAsk`).
import type { Rule } from "@finisher/contracts";
import { unknownWhereOf } from "./rules-unknown-where.ts";

export const BUILTIN_GC_RULE: Rule = Object.freeze({ id: "builtin.workspace-gc", effect: "ask", command: "workspace.gc", layer: "managed", source: "builtin", createdAt: 0 });

const field = (payload: unknown, key: string): unknown => (payload !== null && typeof payload === "object" ? (payload as Record<string, unknown>)[key] : undefined);

/** Whether a call deletes workspace files by gc (module docs). */
export function gcDeletes(tag: string, payload: unknown): boolean {
  if (tag === "workspace.gc") return field(payload, "dryRun") !== true;
  return tag === "agent.session.delete" && field(payload, "gcWorkspace") === true;
}

const EXPLICIT: ReadonlySet<string> = new Set(["workspace.gc", "rpc:workspace.gc"]);

/** Whether an explicit managed allow lifts the built-in ask (module docs); `holds`: whether a rule's `where` holds for this call. */
export function managedLift(rules: readonly Rule[], holds: (where: Rule["where"]) => boolean): boolean {
  return rules.some((r) => r.layer === "managed" && r.effect === "allow" && EXPLICIT.has(r.command) && unknownWhereOf(r.where) === undefined && holds(r.where));
}

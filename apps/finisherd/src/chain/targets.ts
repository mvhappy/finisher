// The branches a call writes to or acts on (its rule's `writes` and `targets` fields), for the
// policy gate (`chain.ts`), the policy and protected-branch stages and the agent side.
import type { FinError, RpcRule } from "@finisher/contracts";
import { Effect } from "effect";
import type { ChainProjects } from "./resolve.ts";

/** The value at dotted `path` of `payload` (`undefined` when any step is missing). */
export const field = (payload: unknown, path: string): unknown =>
  path.split(".").reduce<unknown>((v, k) => (v !== null && typeof v === "object" ? (v as Record<string, unknown>)[k] : undefined), payload);

/**
 * The branch reference at a rule's field `f`: the payload's, else the rule's `branchDefault` for
 * an absent optional `branch` (`project.takeover` without one acts on `main`, U2 stage 3 Task 12).
 */
const refAt = (rule: RpcRule, payload: unknown, f: string): unknown => field(payload, f) ?? (f === "branch" ? rule.branchDefault : undefined);

/**
 * Whether the call writes or acts on a branch: its rule writes, or its payload names one of the
 * rule's `targets` (a `presence.update` without a drag names none: it only shows where its
 * sender looks, #691).
 */
export function actsOnBranch(rule: RpcRule, payload: unknown): boolean {
  return rule.writes !== undefined || (rule.targets ?? []).some((f) => typeof refAt(rule, payload, f) === "string");
}

/** The ids of the branches the call writes to or acts on (its `writes` and `targets` fields), through the store. */
export function resolveWrites(rule: RpcRule, payload: unknown, deps: ChainProjects): Effect.Effect<ReadonlyArray<string>, FinError> {
  const projectId = field(payload, "projectId");
  const refs = [...(rule.writes ?? []), ...(rule.targets ?? [])].map((f) => refAt(rule, payload, f)).filter((v): v is string => typeof v === "string");
  if (typeof projectId !== "string" || refs.length === 0) return Effect.succeed([]);
  return Effect.forEach(refs, (ref) => deps.resolveBranch(projectId, ref));
}

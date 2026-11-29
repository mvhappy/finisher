// The critic by what its role declares and what a person recorded (8J Task 5; plugins-first-class
// §3.2, §4.7; plan Decision 7). Nothing here compares a role's name or a plugin id (gate 3):
//
// - **`isCritic`**: the session's role declared `critic: true` when the session started (agent
//   0022's `roleCritic`). It brings the critic's branch rule (`credentials.ts`, `runtime.ts`) and
//   the `by: critic` attribution (`outcomes.ts`). A session recorded before agent 0022 has no
//   record and is never a critic.
// - **`recordedCritic`**: the `auto` merge gate needs both the flag and the person's record,
//   `autoMerge.critics: [{id, sha256}]`, matched by the hash the session recorded, never by the
//   role as loaded now: a role edited after the session started is not the definition the
//   person confirmed (`criticChanged`).
import type { BranchPolicy } from "@finisher/contracts";
import type { RoleRecord } from "./store-rows.ts";

/** Why a verdict's session does not count as a recorded critic. */
export type CriticRefusal = "criticNotCritic" | "criticNotRecorded" | "criticChanged";

/** Whether the session's role declared `critic: true` (its record; none: never). */
export const isCritic = (record: RoleRecord | undefined): boolean => record?.critic === true;

/** The gate's check of a verdict's session against the policy's recorded critics: none, or why not. */
export function recordedCritic(policy: BranchPolicy, record: RoleRecord | undefined): CriticRefusal | undefined {
  if (record === undefined || !isCritic(record)) return "criticNotCritic";
  const same = (policy.autoMerge.critics ?? []).filter((c) => c.id === record.id);
  if (same.length === 0) return "criticNotRecorded";
  return same.some((c) => c.sha256 === record.sha256) ? undefined : "criticChanged";
}

/** Whether `policy` admits a session of the role it recorded (`autoMerge.roles`, qualified ids; absent: every role). */
export const roleAdmitted = (policy: BranchPolicy, record: RoleRecord | undefined): boolean =>
  policy.autoMerge.roles === undefined || (record !== undefined && policy.autoMerge.roles.includes(record.id));

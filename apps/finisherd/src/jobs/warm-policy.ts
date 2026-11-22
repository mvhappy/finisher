// Whether warm workers run warm or cold, and confined or not (5C-1 Task 11 review H3, plan 7C
// Decision 19 and Task 12; split out of `warm.ts`): read from the job host's `caps()` and
// whether a warm worker's `hello` reported a sandbox it applied to itself. Also when a worker
// is due to be recycled (Decision 36). Pure: the pool (`warm.ts`) passes what it knows.
import type { JobHostCaps } from "@finisher/core-types";
import { RECYCLE_MEMORY_SHARE, WARM_MAX_AGE_S, WARM_MAX_JOBS, type Worker } from "./warm-worker.ts";

type Profile = "worker" | "plugin";

/**
 * Whether a sandbox is in force for `profile`'s warm workers (H3, owner decision): then warm
 * kinds run cold, until the job host grants a warm worker each job's paths instead of the
 * whole jobs root (`caps().perJobGrants`, plan 7C Task 12). The job host's spawner applies
 * each profile on its own (`caps().profiles`, Task 7). A warm worker that sandboxed itself
 * counts for every family.
 */
export function warmSandboxed(caps: JobHostCaps, selfSandboxed: boolean, profile: Profile): boolean {
  // A plugin's grants are its authority key's and never a job's (calls carry the data, sp8b
  // Decision 5), so its warm process needs no per-job grant: plugins stay warm under the
  // profile on every OS (sp8b Task 16, decision J).
  if (profile === "plugin") return false;
  // Per-job grants cover the `worker` profile only (plan 7C Task 12).
  const perJob = caps.perJobGrants && profile === "worker";
  if (selfSandboxed && !perJob) return true;
  return !perJob && caps.profiles[profile] === "enforced";
}

/**
 * Whether `profile`'s warm workers run confined (applied by the spawner, or self-applied):
 * then a warm key is per project and the worker is granted its project's read roots at
 * start (plan 7C Decision 19; owner decision: one warm worker per project and family).
 */
export function warmConfined(caps: JobHostCaps, selfSandboxed: boolean, profile: Profile): boolean {
  return selfSandboxed || caps.profiles[profile] === "enforced";
}

/** A worker of `profile` is expected to confine itself: the spawner applies it, with per-job grants. */
export function warmSelfConfinementExpected(caps: JobHostCaps, profile: Profile): boolean {
  return caps.perJobGrants && profile === "worker" && caps.profiles.worker === "enforced";
}

/** Whether `w` is due to be recycled after a job: it served `maxJobs`, lived `maxAgeS` or reported more than 80 % of its group's limit. */
export function recycleDue(w: Worker, now: number): boolean {
  const f = w.family.warm ?? {};
  if (w.served >= (f.maxJobs ?? WARM_MAX_JOBS)) return true;
  if (now - w.spawnedAt >= (f.maxAgeS ?? WARM_MAX_AGE_S) * 1000) return true;
  return w.memoryBytes !== undefined && w.memory !== undefined && w.memory > RECYCLE_MEMORY_SHARE * w.memoryBytes;
}

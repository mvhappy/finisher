// Where a Codex instance's agent-writable roots and listed paths resolve (`probe-check.ts`
// `AgentPlaces`; review 9R #1), off the event loop (#530, folded in from its review): the probe,
// an instance's start, a probe's completion and the skills recheck each resolve the workspace,
// `workspace/shared/`, every project layer folder, skill and hook path as one path job
// (`path-job.ts` `realpaths`), bounded by `PLACES_DEADLINE_MS`. One that does not answer in time
// (a dead mount) or fails is refused `PROVIDER_UNAVAILABLE {reason: "isolationUnchecked"}`: the
// instance does not start, as when the check itself refuses (fail closed).
import type { FinError } from "@finisher/contracts";
import { posix, win32 } from "node:path";
import { finError } from "../../errors.ts";
import { LATE } from "../path-job.ts";
import { pathWorker, type PathWorker } from "../path-worker.ts";
import type { CodexLaunch } from "./launch.ts";
import { type AgentPlaces, agentRoots, type Placer } from "./probe-check.ts";

/** How long the paths may take to resolve (ms): a home's skills on a slow but alive mount answer well within it. */
export const PLACES_DEADLINE_MS = 10_000;

/** The refusal when the paths did not resolve in time, or the job failed (module docs). */
export function isolationUnchecked(): FinError {
  return finError(
    "PROVIDER_UNAVAILABLE",
    "the Codex instance's skills, hooks and project folders could not be placed in time against the agent's own folders (a folder on a mount that does not answer?); the instance is not started",
    { harness: "codex", reason: "isolationUnchecked" },
    "Make sure the workspace, the Codex home and its skill folders answer (an offline network mount?), then try again.",
  );
}

/** The roots of `plan` and `paths`, placed off the event loop (module docs); absolute paths only (a relative one is never resolved: it counts inside). */
export async function placeAgent(plan: Pick<CodexLaunch, "startParams">, paths: readonly string[], worker: PathWorker = pathWorker(), runMs = PLACES_DEADLINE_MS): Promise<AgentPlaces | FinError> {
  const roots = agentRoots(plan);
  const asked = [...new Set([...roots, ...paths.filter((p) => isAbsolute(p))])];
  const job = { workspace: roots[0] ?? "", platform: process.platform, realpaths: asked };
  const answer = await worker.run(job, process.platform, undefined, runMs);
  const found = answer === LATE ? undefined : answer.realpaths;
  if (found === undefined || found.length !== asked.length) return isolationUnchecked();
  const real = new Map<string, string | null>();
  asked.forEach((p, i) => {
    const r = found[i]!;
    if ("real" in r) real.set(p, r.real);
    else if ("missing" in r) real.set(p, null);
  });
  // A root as written and where it resolves (`cli-paths.ts` `realCwd`: else as written).
  return { roots: [...new Set(roots.flatMap((r) => [r, real.get(r) ?? r]))], real };
}

/** `placeAgent` for `plan` on `worker`: the `Placer` the checks take. */
export const placerFor = (plan: Pick<CodexLaunch, "startParams">, worker?: PathWorker): Placer => (paths) => placeAgent(plan, paths, worker);

const isAbsolute = (p: string): boolean => posix.isAbsolute(p) || win32.isAbsolute(p);

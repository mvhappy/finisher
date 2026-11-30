// A CLI home whose inventory sources reach into what a session may write (reviews 7D codexo-12 C,
// codexo-13; spec §7.4). The guard fails closed on any source it cannot judge (`cli-inventory.ts`),
// so an agent able to write where a source lies — a walked or listed folder, git discovery's
// listings, a missing folder's prospective place, a fixed credential file's target — could plant a
// per-process link there and lock every reader of the shared home out, or toggle another session's
// start. So the rule holds for **every potential source, by every place its walk passes**:
// - at a session's start (`overlapRefusal`, in the path worker: #530), an early, clear refusal naming the folder;
// - at every check (`overlapOf`, `cli-overlap-core.ts`, from `cli-paths.ts`), before any `incomplete`: `inventoryWritable`;
// - server-wide (`serverWideOverlap`, on `agent.providers`): a source in **any** Finisher session's
//   workspace (every project the server knows, `workspaceRoots`, read at each check: review 7D
//   codexo-14; a `workspace` below a `finisher.project.json` only adds), the server's session
//   folders, or the CLI homes' `projects/` (every session's `memory/`). Chosen over a per-session
//   refusal alone: whether a home path lies in some session's writable area is the user's layout,
//   not anything an agent can change, so every session and the providers line agree on it and no
//   agent can make another session refuse or deny by what it does in its own workspace.
// Refusing is chosen over leaving such a source out of the walk: a place the agent can write is no
// credential store the guard can protect, and the user should be told. fin-node-free.
import type { Harness } from "@finisher/contracts";
import { finError } from "../errors.ts";
import { resolveCliHome } from "./cli-home-core.ts";
import { cliHomeParent } from "./cli-home-choice.ts";
import { type CliHome, cliHomeRule, type CliHomeRule } from "./cli-home-rule.ts";
import { pathForPlatform } from "./platform-path.ts";
import { hostEnv, type PathEnv } from "./cli-paths.ts";
import { listWorkspaceRoots, type Overlap, ruleOverlap as overlapNow } from "./cli-overlap-core.ts";
import { LATE } from "./path-job.ts";
import { pathWorker, type PathWorker } from "./path-worker.ts";
import { under } from "../mounts.ts";

export { bothSpellings, type Overlap, overlapOf, WORKSPACE_LISTING_BOUND } from "./cli-overlap-core.ts";

/**
 * How long the overlap check at a session's start or on the `agent.providers` line may run in the
 * path worker (ms; #530): both scopes' inventories and the `workspace/` listings, so longer than a
 * single check's `GUARD_DEADLINE_MS`. Past it the check is refused (`overlapUnchecked`), never
 * waited for on the event loop.
 */
export const OVERLAP_DEADLINE_MS = 10_000;

/** The first overlap of `rule`'s sources (both scopes) with `writable` and, structurally, any session's workspace. */
export function ruleOverlap(rule: CliHomeRule, writable: readonly string[], host: PathEnv = hostEnv(), structural = true): Overlap | undefined {
  return overlapNow(rule, writable, host, structural);
}

/** The server-wide check (`agent.providers`): `rule`'s sources against every session's writable areas. */
export function serverWideOverlap(rule: CliHomeRule, serverWide: readonly string[], env: PathEnv = hostEnv()): Overlap | undefined {
  return ruleOverlap(rule, serverWide, env, true);
}

/** The refusal an overlap gets: names the folder and how to fix it. */
export function overlapError(o: Overlap, harness: Harness) {
  return finError(
    "PROVIDER_UNAVAILABLE",
    `the CLI home's ${o.folder} reaches ${o.at}, where a Finisher session can write, so an agent could lock the CLI-home guard; the session is not started`,
    { harness, reason: "inventoryWritable", folder: o.folder, at: o.at },
    `Move or unlink ${o.folder} so that it no longer points into a session's workspace, shared workspace, memory folder or Finisher's server data, then start the session again.`,
  );
}

/** Throws `PROVIDER_UNAVAILABLE {reason: "inventoryWritable", folder}` when a session may not start on `rule` (module docs). */
export function refuseWritableInventory(rule: CliHomeRule, writable: readonly string[], harness: Harness, env: PathEnv = hostEnv()): void {
  const o = ruleOverlap(rule, writable, env, true);
  if (o !== undefined) throw overlapError(o, harness);
}

/**
 * The server-wide roots besides any session's workspace (`overlapOf`'s structural rule): the
 * server's session folders and the CLI home's `projects/` (every session's `memory/`).
 */
export function serverWideRoots(serverData: string, home: CliHome, projectDirs: readonly string[] = [], env: PathEnv = hostEnv(), sessionRoots?: readonly string[]): string[] {
  return [...serverWideGiven(serverData, home), ...workspaceRoots(projectDirs, env, sessionRoots)];
}

/** `serverWideRoots` without the session roots: the server's session folders and the home's `projects/`, as written. */
export function serverWideGiven(serverData: string, home: CliHome): string[] {
  const { join } = pathForPlatform(/^[A-Za-z]:[\\/]/.test(home.home) ? "win32" : "linux");
  const projects = home.harness === "claudeCode" ? [...new Set([home.dir, ...home.real.slice(0, 1)])].map((d) => join(d, "projects")) : [];
  return [join(serverData, "agents"), ...projects];
}

/** A `workspace/` listing that could not be read in full: refused, never a partial list taken as complete (review 7D codexo-15 S2). */
export function workspaceUnlisted(folder: string, why: string) {
  return finError(
    "PROVIDER_UNAVAILABLE",
    `the session folders in ${folder} could not be listed in full (${why}), so Finisher cannot tell whether a CLI home reaches one; the session is not started`,
    { reason: "workspaceUnlisted", folder },
    `Remove the folders in ${folder} that are no session's, or fix what keeps it from being listed, then start the session again.`,
  );
}

/**
 * The authoritative session roots (reviews 7D codexo-14 S1, codexo-15 S2): each known project's
 * `workspace/` and `workspace/shared/`, and every session folder an agent can write — a relocated
 * `workspace/` or a session folder linked elsewhere is then covered by its real place
 * (`bothSpellings`). The session folders come from the server's own metadata (`sessionRoots`:
 * every session that has not ended, the sessions the server grants), so nothing truncates. With
 * none given (a caller outside the server), each `workspace/` is listed **in full or refused**:
 * past `WORKSPACE_LISTING_BOUND` entries, or on a listing error, `workspaceUnlisted` is thrown.
 * Read at each call, so the answer follows a project's open, close or move and a session's start.
 */
export function workspaceRoots(projectDirs: readonly string[], env: PathEnv = hostEnv(), sessionRoots?: readonly string[]): string[] {
  const listed = listWorkspaceRoots(projectDirs, env, sessionRoots);
  if ("unlisted" in listed) throw workspaceUnlisted(listed.unlisted.folder, listed.unlisted.why);
  return listed.roots;
}

/** The refusal when the overlap check did not finish within `OVERLAP_DEADLINE_MS`, or failed. */
export function overlapUnchecked(harness: Harness) {
  return finError(
    "PROVIDER_UNAVAILABLE",
    "the CLI home and the session folders could not be checked in time for a folder a Finisher session can write (a folder on a mount that does not answer?), so an agent could lock the CLI-home guard; the session is not started",
    { harness, reason: "inventoryUnchecked" },
    "Make sure the CLI home and the project folders answer (an offline network mount?), then start the session again.",
  );
}

/**
 * The overlap check (module docs) off the event loop (#530): `rule`'s inventories against `given`
 * and every session root (`workspaceRoots`: listed in the path worker when `sessionRoots` is not
 * given), as one path job bounded by `OVERLAP_DEADLINE_MS`. The refusal, or undefined.
 *
 * Another project or session whose folder lies on a mount a path worker thread is stuck on
 * (`PathWorker.places`) is left out of the check and named to `skipped`, rather than refusing
 * every start while that mount is dead (#530 review): a CLI-home source that reaches it is still
 * refused (its walk meets the stuck place, so the check is late), but one that reaches it only
 * through a link elsewhere is not seen until the mount answers. `given` (this session's own
 * roots, the server's session folders, the home's `projects/`) is never left out.
 */
export async function overlapRefusal(
  rule: CliHomeRule,
  given: readonly string[],
  projectDirs: readonly string[],
  sessionRoots: readonly string[] | undefined,
  harness: Harness,
  platform: NodeJS.Platform | PathEnv,
  worker: PathWorker = pathWorker(),
  runMs = OVERLAP_DEADLINE_MS,
  skipped?: (folders: readonly string[]) => void,
): Promise<ReturnType<typeof overlapError> | undefined> {
  const { writableNow: _w, ...data } = rule;
  const on = typeof platform === "string" ? platform : platform.platform;
  const places = worker.places;
  const env = { platform: on, path: pathForPlatform(on) };
  const stuck = (p: string) => places.some((place) => under(p, place, env));
  const left = [...projectDirs.filter(stuck), ...(sessionRoots ?? []).filter(stuck)];
  if (left.length > 0) skipped?.(left);
  const roots = sessionRoots?.filter((p) => !stuck(p));
  const job = { workspace: rule.home, platform: on, overlap: { rule: data, given, projectDirs: projectDirs.filter((p) => !stuck(p)), ...(roots === undefined ? {} : { sessionRoots: roots }) } };
  const answer = await worker.run(job, platform, undefined, runMs);
  const checked = answer === LATE ? undefined : answer.checked;
  if (checked === undefined) return overlapUnchecked(harness);
  if (checked.unlisted !== undefined) return workspaceUnlisted(checked.unlisted.folder, checked.unlisted.why);
  return checked.overlap === undefined ? undefined : overlapError(checked.overlap, harness);
}

/**
 * The `agent.providers` line's check (review 7D codexo-13): whether `harness`'s CLI home has an
 * inventory source in any session's writable area, checked off the event loop (`overlapRefusal`).
 * Undefined when it has none, or no home.
 */
export async function homeOverlapProblem(
  harness: Harness,
  serverData: string,
  platform: NodeJS.Platform,
  parent: NodeJS.ProcessEnv,
  projectDirs: readonly string[] = [],
  sessionRoots?: readonly string[],
  worker?: PathWorker,
  skipped?: (folders: readonly string[]) => void,
): Promise<ReturnType<typeof overlapError> | undefined> {
  const home = await resolveCliHome(harness, platform, await cliHomeParent(harness, serverData, platform, parent));
  if (home === undefined) return undefined;
  const rule = cliHomeRule(home, home.home, platform);
  // A workspace that cannot be listed in full is a problem on the line too (review 7D codexo-15 S2).
  return overlapRefusal(rule, serverWideGiven(serverData, home), projectDirs, sessionRoots, harness, platform, worker, undefined, skipped);
}

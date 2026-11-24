// A CLI home whose inventory sources reach into what a session may write (reviews 7D codexo-12 C,
// codexo-13; spec §7.4). The guard fails closed on any source it cannot judge (`cli-inventory.ts`),
// so an agent able to write where a source lies — a walked or listed folder, git discovery's
// listings, a missing folder's prospective place, a fixed credential file's target — could plant a
// per-process link there and lock every reader of the shared home out, or toggle another session's
// start. So the rule holds for **every potential source, by every place its walk passes**:
// - at a session's start (`refuseWritableInventory`), an early, clear refusal naming the folder;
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
import { type CliHome, cliHomeRule, type CliHomeRule, ruleFor } from "./cli-home-rule.ts";
import { pathForPlatform } from "./platform-path.ts";
import { inventory } from "./cli-inventory.ts";
import { oneCheck } from "./cli-kernel.ts";
import { hostEnv, type PathEnv } from "./cli-paths.ts";
import { bothSpellings, type Overlap, overlapOf } from "./cli-overlap-core.ts";

export { bothSpellings, type Overlap, overlapOf } from "./cli-overlap-core.ts";

/** The first overlap of `rule`'s sources (both scopes) with `writable` and, structurally, any session's workspace. */
export function ruleOverlap(rule: CliHomeRule, writable: readonly string[], host: PathEnv = hostEnv(), structural = true): Overlap | undefined {
  const env = oneCheck(host);
  const roots = bothSpellings(writable, env);
  for (const r of [ruleFor(rule, true), ruleFor(rule, false)]) {
    const o = overlapOf(inventory(r, env), roots, env, structural);
    if (o !== undefined) return o;
  }
  return undefined;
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
  const { join } = pathForPlatform(/^[A-Za-z]:[\\/]/.test(home.home) ? "win32" : "linux");
  const projects = home.harness === "claudeCode" ? [...new Set([home.dir, ...home.real.slice(0, 1)])].map((d) => join(d, "projects")) : [];
  return [join(serverData, "agents"), ...projects, ...workspaceRoots(projectDirs, env, sessionRoots)];
}

/** The most entries a project's `workspace/` listing reads when no session metadata is given. */
export const WORKSPACE_LISTING_BOUND = 10_000;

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
  const out: string[] = [];
  for (const dir of projectDirs) {
    const ws = env.path.join(dir, "workspace");
    out.push(ws, env.path.join(ws, "shared"));
  }
  if (sessionRoots !== undefined) return [...out, ...sessionRoots];
  for (const dir of projectDirs) {
    const ws = env.path.join(dir, "workspace");
    let entries: ReturnType<PathEnv["readdir"]>;
    try {
      entries = env.readdir(ws);
    } catch (e) {
      throw workspaceUnlisted(ws, `listing it failed: ${(e as { code?: unknown }).code ?? "error"}`);
    }
    if (entries === null) {
      // Not there (or no folder): no session folder to list. A folder it cannot open is refused.
      let id;
      try {
        id = env.fileId(ws);
      } catch {
        throw workspaceUnlisted(ws, "it cannot be read");
      }
      if (id !== null && !id.isFile) throw workspaceUnlisted(ws, "it cannot be opened");
      continue;
    }
    let n = 0;
    try {
      for (const e of entries) {
        if (++n > WORKSPACE_LISTING_BOUND) throw workspaceUnlisted(ws, `more than ${WORKSPACE_LISTING_BOUND} entries`);
        out.push(env.path.join(ws, e.name));
      }
    } catch (e) {
      if ((e as { details?: { reason?: unknown } }).details?.reason === "workspaceUnlisted") throw e;
      throw workspaceUnlisted(ws, `listing it failed: ${(e as { code?: unknown }).code ?? "error"}`);
    }
  }
  return out;
}

/**
 * The `agent.providers` line's check (review 7D codexo-13): whether `harness`'s CLI home has an
 * inventory source in any session's writable area. Undefined when it has none, or no home.
 */
export async function homeOverlapProblem(
  harness: Harness,
  serverData: string,
  platform: NodeJS.Platform,
  parent: NodeJS.ProcessEnv,
  projectDirs: readonly string[] = [],
  sessionRoots?: readonly string[],
): Promise<ReturnType<typeof overlapError> | undefined> {
  const home = await resolveCliHome(harness, platform, parent);
  if (home === undefined) return undefined;
  const rule = cliHomeRule(home, home.home, platform);
  const env = hostEnv(platform);
  let roots: string[];
  try {
    roots = serverWideRoots(serverData, home, projectDirs, env, sessionRoots);
  } catch (e) {
    // A workspace that cannot be listed in full is a problem on the line too (review 7D codexo-15 S2).
    if ((e as { details?: { reason?: unknown } }).details?.reason === "workspaceUnlisted") return e as ReturnType<typeof overlapError>;
    throw e;
  }
  const o = serverWideOverlap(rule, roots, env);
  return o === undefined ? undefined : overlapError(o, harness);
}

// A CLI home whose inventory sources reach into what a session may write (reviews 7D codexo-12 C,
// codexo-13; spec §7.4). The guard fails closed on any source it cannot judge (`cli-inventory.ts`),
// so an agent able to write where a source lies — a walked or listed folder, git discovery's
// listings, a missing folder's prospective place, a fixed credential file's target — could plant a
// per-process link there and lock every reader of the shared home out, or toggle another session's
// start. So the rule holds for **every potential source, by every place its walk passes**:
// - at a session's start (`refuseWritableInventory`), an early, clear refusal naming the folder;
// - at every check (`overlapOf`, from `cli-paths.ts`), before any `incomplete`: `inventoryWritable`;
// - server-wide (`serverWideOverlap`, on `agent.providers`): a source in **any** Finisher session's
//   workspace (any `<project>/workspace/…` below a `finisher.project.json`), the server's session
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
import { type Inventory, inventory } from "./cli-inventory.ts";
import { hostEnv, type PathEnv, within } from "./cli-paths.ts";

/** The project file that marks a Finisher project folder (`fin-sandbox` `PROJECT_STATE`). */
const PROJECT_FILE = "finisher.project.json";

/** Where a source overlaps a writable area: the source as named, and the place its walk passed. */
export interface Overlap {
  readonly folder: string;
  readonly at: string;
}

/**
 * The first source of `inv` that lies in one of `writable` (by any place its walk passes; a source
 * whose subtree counts also when it holds one), or, `structural`, in any Finisher project's
 * `workspace/`; else undefined. Places are compared as the platform compares names (`within`).
 */
export function overlapOf(inv: Inventory, writable: readonly string[], env: PathEnv, structural = false): Overlap | undefined {
  const projectAt = new Map<string, boolean>();
  const isProject = (dir: string) => {
    let v = projectAt.get(dir);
    if (v === undefined) {
      try {
        v = env.fileId(env.path.join(dir, PROJECT_FILE))?.isFile === true;
      } catch {
        v = false;
      }
      projectAt.set(dir, v);
    }
    return v;
  };
  /** `p` lies below a `workspace` folder whose parent is a Finisher project. */
  const inSomeWorkspace = (p: string) => {
    for (let cur = p, up = env.path.dirname(cur); up !== cur; cur = up, up = env.path.dirname(cur)) {
      if (env.path.basename(cur) === "workspace" && isProject(up)) return true;
    }
    return false;
  };
  for (const s of inv.sources) {
    for (const at of s.passes) {
      if (writable.some((w) => within(at, w, env))) return { folder: s.path, at };
      if (structural && inSomeWorkspace(at)) return { folder: s.path, at };
    }
    // A source whose subtree counts must not hold a writable root either: by where it lands (the
    // walk's last place), not by the ancestors on its way.
    const end = s.passes[s.passes.length - 1];
    if (s.whole && end !== undefined) {
      const w = writable.find((x) => within(x, end, env));
      if (w !== undefined) return { folder: s.path, at: w };
    }
  }
  return undefined;
}

/** The writable roots as given and as resolved. */
export function bothSpellings(writable: readonly string[], env: PathEnv): string[] {
  const real = (p: string) => {
    try {
      return env.realpath(p);
    } catch {
      return p;
    }
  };
  return [...new Set(writable.flatMap((w) => [w, real(w)]))];
}

/** The first overlap of `rule`'s sources (both scopes) with `writable` and, structurally, any session's workspace. */
export function ruleOverlap(rule: CliHomeRule, writable: readonly string[], env: PathEnv = hostEnv(), structural = true): Overlap | undefined {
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
export function serverWideRoots(serverData: string, home: CliHome): string[] {
  const { join } = pathForPlatform(/^[A-Za-z]:[\\/]/.test(home.home) ? "win32" : "linux");
  const projects = home.harness === "claudeCode" ? [...new Set([home.dir, ...home.real.slice(0, 1)])].map((d) => join(d, "projects")) : [];
  return [join(serverData, "agents"), ...projects];
}

/**
 * The `agent.providers` line's check (review 7D codexo-13): whether `harness`'s CLI home has an
 * inventory source in any session's writable area. Undefined when it has none, or no home.
 */
export async function homeOverlapProblem(harness: Harness, serverData: string, platform: NodeJS.Platform, parent: NodeJS.ProcessEnv): Promise<ReturnType<typeof overlapError> | undefined> {
  const home = await resolveCliHome(harness, platform, parent);
  if (home === undefined) return undefined;
  const rule = cliHomeRule(home, home.home, platform);
  const o = serverWideOverlap(rule, serverWideRoots(serverData, home), hostEnv(platform));
  return o === undefined ? undefined : overlapError(o, harness);
}

// The overlap check's core (`cli-overlap.ts` module docs): whether an inventory source lies in a
// writable area. Kept apart from the refusals and the `agent.providers` line, which build errors,
// so that the path worker's thread (`path-job.ts`, #288) loads no `effect` or `@finisher/contracts`
// (#576): only the guard's own modules. fin-node-free.
import { type CliHomeRule, ruleFor } from "./cli-home-rule.ts";
import { foldOf, type Inventory, inventory } from "./cli-inventory.ts";
import { oneCheck } from "./cli-kernel.ts";
import { type PathEnv, within } from "./cli-paths.ts";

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
  const fold = foldOf(env.platform);
  /** `p` lies below a `workspace` folder whose parent is a Finisher project (folded as the platform folds: review 7D codexo-14 S2). A supplement only: the authoritative roots are `writable`. */
  const inSomeWorkspace = (p: string) => {
    for (let cur = p, up = env.path.dirname(cur); up !== cur; cur = up, up = env.path.dirname(cur)) {
      if (fold(env.path.basename(cur)) === "workspace" && isProject(up)) return true;
    }
    return false;
  };
  // Every folder the walk entered counts like a source, by its real place (review 7D codexo-14 S1:
  // a whole source's descendants), so a writable root below a whole source is seen too.
  const all = [...inv.sources, ...inv.walked.map((f) => ({ path: f.dir, passes: [f.real], whole: f.whole }))];
  // `within` by set lookups (each place's ancestors against the roots; a landing place against the
  // roots' ancestors), so the cost grows with path depth, not with sources x roots (codexo-14 PC run).
  const key = (x: string) => env.path.resolve(fold(x));
  const upFrom = function* (x: string) {
    for (let cur = key(x), up = env.path.dirname(cur); ; cur = up, up = env.path.dirname(cur)) {
      yield cur;
      if (up === cur) return;
    }
  };
  const roots = new Set(writable.map(key));
  const aboveRoots = new Set(writable.flatMap((w) => [...upFrom(w)]));
  const inRoot = (at: string) => {
    for (const a of upFrom(at)) if (roots.has(a)) return true;
    return false;
  };
  for (const s of all) {
    for (const at of s.passes) {
      if (inRoot(at)) return { folder: s.path, at };
      if (structural && inSomeWorkspace(at)) return { folder: s.path, at };
    }
    // A source whose subtree counts must not hold a writable root either: by where it lands (the
    // walk's last place), not by the ancestors on its way.
    const end = s.passes[s.passes.length - 1];
    if (s.whole && end !== undefined && aboveRoots.has(key(end))) {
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
export function ruleOverlap(rule: CliHomeRule, writable: readonly string[], host: PathEnv, structural = true): Overlap | undefined {
  const env = oneCheck(host);
  const roots = bothSpellings(writable, env);
  for (const r of [ruleFor(rule, true), ruleFor(rule, false)]) {
    const o = overlapOf(inventory(r, env), roots, env, structural);
    if (o !== undefined) return o;
  }
  return undefined;
}

/** The most entries a project's `workspace/` listing reads when no session metadata is given. */
export const WORKSPACE_LISTING_BOUND = 10_000;

/** A `workspace/` folder that could not be listed in full, and why (`cli-overlap.ts` `workspaceUnlisted`). */
export interface Unlisted {
  readonly folder: string;
  readonly why: string;
}

/** `cli-overlap.ts` `workspaceRoots` (its docs), the folder that could not be listed returned, not thrown. */
export function listWorkspaceRoots(projectDirs: readonly string[], env: PathEnv, sessionRoots?: readonly string[]): { readonly roots: string[] } | { readonly unlisted: Unlisted } {
  const out: string[] = [];
  for (const dir of projectDirs) {
    const ws = env.path.join(dir, "workspace");
    out.push(ws, env.path.join(ws, "shared"));
  }
  if (sessionRoots !== undefined) return { roots: [...out, ...sessionRoots] };
  for (const dir of projectDirs) {
    const ws = env.path.join(dir, "workspace");
    const unlisted = (why: string) => ({ unlisted: { folder: ws, why } });
    let entries: ReturnType<PathEnv["readdir"]>;
    try {
      entries = env.readdir(ws);
    } catch (e) {
      return unlisted(`listing it failed: ${String((e as { code?: unknown }).code ?? "error")}`);
    }
    if (entries === null) {
      // Not there (or no folder): no session folder to list. A folder it cannot open is refused.
      let id;
      try {
        id = env.fileId(ws);
      } catch {
        return unlisted("it cannot be read");
      }
      if (id !== null && !id.isFile) return unlisted("it cannot be opened");
      continue;
    }
    let n = 0;
    try {
      for (const e of entries) {
        if (++n > WORKSPACE_LISTING_BOUND) return unlisted(`more than ${WORKSPACE_LISTING_BOUND} entries`);
        out.push(env.path.join(ws, e.name));
      }
    } catch (e) {
      return unlisted(`listing it failed: ${String((e as { code?: unknown }).code ?? "error")}`);
    }
  }
  return { roots: out };
}

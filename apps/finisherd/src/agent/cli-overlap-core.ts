// The overlap check's core (`cli-overlap.ts` module docs): whether an inventory source lies in a
// writable area. Kept apart from the refusals and the `agent.providers` line, which build errors,
// so that the path worker's thread (`path-job.ts`, #288) loads no `effect` or `@finisher/contracts`
// (#576): only the guard's own modules. fin-node-free.
import { foldOf, type Inventory } from "./cli-inventory.ts";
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

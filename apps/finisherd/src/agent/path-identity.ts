// What a decision resolved a target to, as the built-in workspace tools are held to it (#589 gap
// 3; spec agent §7.4, "The built-in tools open what the rules decided on"). Taken while the path
// rules decide (`path-rules.ts` `RequestPaths`, right after the target is spelled, only for a
// request that asks for it: `ProviderRequest.bind`), never later:
//
// - `path`: the real path the rules decided on (the name a rule matched or did not match);
// - `id`: that entry's own identity (`dev:ino`, read with `lstat`, so a link at the path is the
//   link's), when the entry exists, is no link and the path is still its own real path;
// - `anchor`: the nearest existing folder at or above the path's folder, by its real path and
//   identity (a write lands by name in a folder the rules named; a new file has no `id`).
//
// An identity that cannot be read, or reads 0 or all ones (no file id on that volume), is left
// out, and a tool bound to a decision without one refuses (`workspace-tools.ts`): fail closed.
import type { PathEnv } from "./cli-kernel.ts";

export interface Decided {
  readonly path: string;
  readonly id?: string;
  readonly anchor?: { readonly path: string; readonly id: string };
}

const ALL_ONES = 0xffff_ffff_ffff_ffffn;

/** An identity as compared (`dev:ino`), or undefined where it cannot be: absent, 0 or all ones. */
export function identity(st: { readonly dev?: bigint | number; readonly ino?: bigint | number } | undefined): string | undefined {
  if (st?.dev === undefined || st.ino === undefined) return undefined;
  const ino = BigInt(st.ino);
  return ino === 0n || ino === ALL_ONES ? undefined : `${BigInt(st.dev)}:${ino}`;
}

/** The entry at `p` by its own identity, when `p` is its own real path and no link (module docs). */
function own(p: string, env: PathEnv): { readonly id: string | undefined; readonly exists: boolean } {
  let st: ReturnType<PathEnv["lstat"]>;
  try {
    st = env.lstat(p);
  } catch (e) {
    return { id: undefined, exists: (e as { code?: unknown }).code !== "ENOENT" && (e as { code?: unknown }).code !== "ENOTDIR" };
  }
  if (st.isSymbolicLink()) return { id: undefined, exists: true };
  let real: string;
  try {
    real = env.realpath(p);
  } catch {
    return { id: undefined, exists: true };
  }
  return { id: real === p ? identity(st) : undefined, exists: true };
}

/** What the decision resolved real path `real` to (module docs). */
export function decidedOf(real: string, env: PathEnv): Decided {
  const self = own(real, env);
  let dir = env.path.dirname(real);
  for (;;) {
    const d = own(dir, env);
    if (d.exists) return { path: real, ...(self.id === undefined ? {} : { id: self.id }), ...(d.id === undefined ? {} : { anchor: { path: dir, id: d.id } }) };
    const up = env.path.dirname(dir);
    if (up === dir) return { path: real, ...(self.id === undefined ? {} : { id: self.id }) };
    dir = up;
  }
}

/**
 * Why a decision failed closed for want of time (`Explained.late`): the request's paths, whose
 * path-worker job ran past a bound or reached a place a worker is stuck on (`path`, #530), a rule's
 * folder that never answered (`ruleFolder`, with the rule and folder), or the guard's path-worker
 * job past a bound (`pathWorker`), or a project's rule files not read in time (`rulesFile`, `rule-layers.ts`).
 */
export interface Late {
  readonly what: "path" | "ruleFolder" | "pathWorker" | "rulesFile";
  readonly rule?: string;
  readonly folder?: string;
}

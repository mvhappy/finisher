// One path job of the permission engine (#288): the CLI-home guard (`cli-paths.ts`
// `cliHomeVerdict`), its `inventoryWritable` folder (`cli-overlap.ts` `overlapOf` of the
// inventory) and the plan/Q3a write check (`insideAsOpened`), unchanged, as plain data in and out.
// The path worker (`path-worker.ts`) runs it off the event loop; a test's virtual file system (a
// `PathEnv` object, which cannot cross a thread) runs it in-process.
//
// - **Plain data only.** The rule crosses without `writableNow` (a function): the main thread
//   reads it into `writable` first (`guardJob`), the list as given. Its spellings (the resolved
//   place of each root, `bothSpellings`) are taken here, in the worker, so the main thread never
//   resolves a path for the guard. `null`: the list could not be enumerated in full (the rule's
//   own `workspaceUnlisted`), which fails closed exactly as before (`incomplete`, no folder named).
// - **Never throws**: anything that does is the deny answer (`DENIED`).
import type { CliHomeRule } from "./cli-home-rule.ts";
import { envOf, type PathEnv } from "./cli-kernel.ts";
import { inventory } from "./cli-inventory.ts";
import { bothSpellings, overlapOf } from "./cli-overlap.ts";
import { type CliHomeVerdict, cliHomeVerdict, insideAsOpened } from "./cli-paths.ts";
import type { WorkspaceOf } from "./session-workspace.ts";

/** The guard's part: the rule in force (`ruleFor`) without its `writableNow`, and what it may write. */
export interface GuardJob {
  readonly rule: Omit<CliHomeRule, "writableNow">;
  /** `writableNow()` (else `writable`) as given; null when it threw; absent when the rule has neither. */
  readonly writable?: readonly string[] | null;
  readonly tool: string;
  readonly input: unknown;
}

/** The write check's part: every path the write tool writes (none empty), the CLI home and whether its kernel path counts. */
export interface WriteJob {
  readonly written: readonly unknown[];
  readonly home?: string;
  readonly resolved: boolean;
}

export interface PathJob {
  readonly workspace: WorkspaceOf;
  readonly platform: NodeJS.Platform;
  readonly guard?: GuardJob;
  readonly write?: WriteJob;
}

/** The guard's verdict (with `guard`), its folder (`inventoryWritable`), and whether every write is inside (with `write`, when the guard allowed). */
export interface PathAnswer {
  readonly verdict?: CliHomeVerdict;
  readonly folder?: string;
  readonly inside?: boolean;
}

/** The answer when a job cannot be answered (a deadline, a dead worker, an error): the guard denies, the write is outside. */
export const DENIED: PathAnswer = Object.freeze({ verdict: "unresolvable", inside: false });

/** The guard's part of a job (module docs): reads `writableNow` here, on the caller's thread. */
export function guardJob(rule: CliHomeRule, tool: string, input: unknown): GuardJob {
  const { writableNow, ...data } = rule;
  let writable: readonly string[] | null | undefined;
  try {
    writable = writableNow?.() ?? rule.writable;
  } catch {
    writable = null;
  }
  return { rule: data, ...(writable === undefined ? {} : { writable }), tool, input };
}

const unlisted = (): readonly string[] => {
  throw new Error("the writable roots could not be enumerated");
};

/** Runs `job` on `platform` (default its own: this thread's file system); module docs. */
export function runPathJob(job: PathJob, platform: NodeJS.Platform | PathEnv = job.platform): PathAnswer {
  try {
    const env = envOf(platform);
    let verdict: CliHomeVerdict | undefined;
    let folder: string | undefined;
    if (job.guard !== undefined) {
      const { writable, tool, input } = job.guard;
      const spelled = writable === undefined || writable === null ? writable : bothSpellings(writable, env);
      const { writable: _w, ...base } = job.guard.rule;
      const rule: CliHomeRule = spelled === undefined ? base : spelled === null ? { ...base, writableNow: unlisted } : { ...base, writable: spelled };
      verdict = cliHomeVerdict(rule, job.workspace, tool, input, platform);
      if (verdict === "inventoryWritable" && spelled !== undefined && spelled !== null) folder = overlapOf(inventory(rule, env), spelled, env, true)?.folder;
      if (verdict !== false) return { verdict, ...(folder === undefined ? {} : { folder }) };
    }
    if (job.write === undefined) return verdict === undefined ? {} : { verdict };
    const { written, home, resolved } = job.write;
    const inside = written.every((w) => insideAsOpened(job.workspace, w, home, resolved, platform));
    return { ...(verdict === undefined ? {} : { verdict }), inside };
  } catch {
    return DENIED;
  }
}

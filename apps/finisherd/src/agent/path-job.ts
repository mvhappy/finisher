// One path job of the permission engine (#288): the CLI-home guard (`cli-paths.ts`
// `cliHomeVerdict`), its `inventoryWritable` folder (`cli-overlap.ts` `overlapOf` of the
// inventory) and the plan/Q3a write check (`insideAsOpened`), unchanged; or (#530) a request's
// own paths as the path rules take them (`path-spell.ts` `resolveRequest`), or a card's target as
// answer time names it (`portable-names.ts` `portableNowAt`). Plain data in and out. The path
// worker (`path-worker.ts`) runs it off the event loop; a test's virtual file system (a `PathEnv`
// object, which cannot cross a thread) runs it in-process.
//
// - **Plain data only.** The rule crosses without `writableNow` (a function): the main thread
//   reads it into `writable` first (`guardJob`), the list as given. Its spellings (the resolved
//   place of each root, `bothSpellings`) are taken here, in the worker, and only when the guard
//   reaches its overlap check (a URL or a path refused earlier resolves none). `null`: the list
//   could not be enumerated in full (the rule's own `workspaceUnlisted`), which fails closed
//   exactly as before (`incomplete`, no folder named).
// - **Paths only, never content** (#288 review): the input crosses projected onto the fields the
//   guard reads (`guardInput`: the tool's path fields, Glob's `pattern`, a patch's `path` and
//   `move_path`), so a `Write`'s `content`, an `Edit`'s strings or a patch's `diff` never reach the
//   thread; a field that is not a scalar crosses as `{}` (the guard refuses it alike).
// - **Never throws**: anything that does is the deny answer (`DENIED`): the guard denies, the
//   write is outside, and a spelling or a naming has no answer (the path rules fail closed).
import type { CliHomeRule } from "./cli-home-rule.ts";
import { envOf, type PathEnv } from "./cli-kernel.ts";
import { inventory } from "./cli-inventory.ts";
import { bothSpellings, listWorkspaceRoots, type Overlap, overlapOf, ruleOverlap, type Unlisted } from "./cli-overlap-core.ts";
import { cliResolve, type CliHomeVerdict, cliHomeVerdict, guardFields, insideAsOpened, kernelPath } from "./cli-paths.ts";
import { pathForPlatform } from "./platform-path.ts";
import { type FileAsk, type FileGot, readFileAsk, type WriteAsk, type Wrote, writeFileAsk } from "./path-files.ts";
import { field, patchInput, put, rawOf, type Resolved, resolveRequest, type SpellJob } from "./path-spell.ts";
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

/** A card's target at answer time (`portable-names.ts`): its kernel path, and the session's workspace's real path (`remember.ts`: the workspace alone). */
export interface NamingJob {
  readonly target?: string;
  readonly workspace?: string;
}

/** A naming's answer: `ok: false` when the workspace fails otherwise than gone; else the target's kernel path (null: it does not resolve, or none asked) and the workspace's real path (absent: not asked, or gone). */
export type Named = { readonly ok: false } | { readonly ok: true; readonly real: string | null; readonly workspace?: string };

/** The overlap check at a session's start or on the providers line (`cli-overlap.ts` `overlapRefusal`): the rule, the writable roots as given, the projects whose session roots count. */
export interface OverlapJob {
  readonly rule: Omit<CliHomeRule, "writableNow">;
  readonly given: readonly string[];
  readonly projectDirs: readonly string[];
  readonly sessionRoots?: readonly string[];
}

export interface PathJob {
  readonly workspace: WorkspaceOf;
  readonly platform: NodeJS.Platform;
  readonly guard?: GuardJob;
  readonly write?: WriteJob;
  /** A request's own paths (#530): with it, the job does nothing else. */
  readonly spell?: SpellJob;
  /** A card's target at answer time: with it, the job does nothing else. */
  readonly naming?: NamingJob;
  /** The overlap check: with it, the job does nothing else. */
  readonly overlap?: OverlapJob;
  /** Absolute paths to resolve (`realpath`), as a Codex instance's isolation check places them (`codex/agent-places.ts`): with it, the job does nothing else. */
  readonly realpaths?: readonly string[];
  /** A project's configuration files to read (`path-files.ts`, `file-cache.ts` `prefetchFiles`): with it, the job does nothing else. */
  readonly files?: { readonly asks: readonly FileAsk[]; readonly racyMs: number };
  /** A rules file to write (`path-files.ts` `writeFileAsk`): with it, the job does nothing else. */
  readonly writeFile?: WriteAsk;
}

/** One path of a `realpaths` job: its real path, `missing` (nothing there: `ENOENT`), or neither (any other failure). */
export type RealPath = { readonly real: string } | { readonly missing: true } | Record<string, never>;

/** The guard's verdict (with `guard`), its folder (`inventoryWritable`), and whether every write is inside (with `write`, when the guard allowed); a spelling's or a naming's answer. */
export interface PathAnswer {
  readonly verdict?: CliHomeVerdict;
  readonly folder?: string;
  readonly inside?: boolean;
  readonly resolved?: Resolved;
  readonly named?: Named;
  readonly checked?: { readonly overlap?: Overlap; readonly unlisted?: Unlisted };
  readonly realpaths?: readonly RealPath[];
  readonly files?: readonly FileGot[];
  readonly wrote?: Wrote;
}

/** The answer when a job cannot be answered (a deadline, a dead worker, an error): the guard denies, the write is outside. */
export const DENIED: PathAnswer = Object.freeze({ verdict: "unresolvable", inside: false });
/** The same answer for a job past a bound (a deadline, a full queue, a stuck worker; `path-worker.ts`), told from a failure's by identity (`permissions.ts`, `Explained.late`). */
export const LATE: PathAnswer = Object.freeze({ verdict: "unresolvable", inside: false });

/** The fields of `input` the guard reads of `tool` (module docs), and nothing else. */
export function guardInput(tool: string, input: unknown): Record<string, unknown> {
  if (tool === "apply_patch") return patchInput(input);
  const out: Record<string, unknown> = {};
  for (const k of [...guardFields(tool), ...(tool === "Glob" ? ["pattern"] : [])]) put(out, k, field(input, k));
  return out;
}

/** The guard's part of a job (module docs): reads `writableNow` here, on the caller's thread. */
export function guardJob(rule: CliHomeRule, tool: string, input: unknown): GuardJob {
  const { writableNow, ...data } = rule;
  let writable: readonly string[] | null | undefined;
  try {
    writable = writableNow?.() ?? rule.writable;
  } catch {
    writable = null;
  }
  return { rule: data, ...(writable === undefined ? {} : { writable }), tool, input: guardInput(tool, input) };
}

/** The write check's part of a job: the written paths (a value that is not text crosses as null, refused alike). */
export function writeJob(written: readonly unknown[], home: string | undefined, resolved: boolean): WriteJob {
  return { written: written.map((w) => (typeof w === "string" ? w : null)), ...(home === undefined ? {} : { home }), resolved };
}

const unlisted = (): readonly string[] => {
  throw new Error("the writable roots could not be enumerated");
};

/** Runs `job` on `platform` (default its own: this thread's file system); module docs. */
export function runPathJob(job: PathJob, platform: NodeJS.Platform | PathEnv = job.platform): PathAnswer {
  try {
    const env = envOf(platform);
    if (job.spell !== undefined) return { resolved: resolveRequest(job.workspace, job.spell, env) };
    if (job.naming !== undefined) return { named: nameNow(job.naming, env) };
    if (job.realpaths !== undefined) return { realpaths: job.realpaths.map((p) => realOf(p, env)) };
    if (job.writeFile !== undefined) return { wrote: writeFileAsk(job.writeFile, env) };
    if (job.files !== undefined) {
      const { asks, racyMs } = job.files;
      return { files: asks.map((a) => readFileAsk(a, env, racyMs)) };
    }
    if (job.overlap !== undefined) {
      const o = job.overlap;
      const listed = listWorkspaceRoots(o.projectDirs, env, o.sessionRoots);
      if ("unlisted" in listed) return { checked: { unlisted: listed.unlisted } };
      const overlap = ruleOverlap(o.rule, [...o.given, ...listed.roots], env, true);
      return { checked: overlap === undefined ? {} : { overlap } };
    }
    let verdict: CliHomeVerdict | undefined;
    if (job.guard !== undefined) {
      const { writable, tool, input } = job.guard;
      // Spelled once, and only when the guard asks (module docs).
      let spelled: readonly string[] | undefined;
      const spell = (list: readonly string[]) => (spelled ??= bothSpellings(list, env));
      const { writable: _w, ...base } = job.guard.rule;
      const rule: CliHomeRule = writable === undefined ? base : writable === null ? { ...base, writableNow: unlisted } : { ...base, writableNow: () => spell(writable) };
      verdict = cliHomeVerdict(rule, job.workspace, tool, input, platform);
      if (verdict !== false) {
        const folder = verdict === "inventoryWritable" && writable !== undefined && writable !== null ? overlapOf(inventory(rule, env), spell(writable), env, true)?.folder : undefined;
        return { verdict, ...(folder === undefined ? {} : { folder }) };
      }
    }
    if (job.write === undefined) return verdict === undefined ? {} : { verdict };
    const { written, home, resolved } = job.write;
    const inside = written.every((w) => insideAsOpened(job.workspace, w, home, resolved, platform));
    return { ...(verdict === undefined ? {} : { verdict }), inside };
  } catch {
    return DENIED;
  }
}

/** `p`'s real path, or whether it is missing (`RealPath`). */
function realOf(p: string, env: PathEnv): RealPath {
  try {
    return { real: env.realpath(p) };
  } catch (e) {
    return (e as { code?: unknown } | null)?.code === "ENOENT" ? { missing: true } : {};
  }
}

/** A card's target now (`NamingJob`): the workspace's real path first, then the target's kernel path. */
function nameNow(job: NamingJob, env: PathEnv): Named {
  let workspace: string | undefined;
  if (job.workspace !== undefined) {
    try {
      workspace = env.realpath(job.workspace);
    } catch (e) {
      const code = (e as { code?: unknown } | null)?.code;
      if (code !== "ENOENT" && code !== "ENOTDIR") return { ok: false };
    }
  }
  return { ok: true, real: job.target === undefined ? null : kernelPath(job.target, env), ...(workspace === undefined ? {} : { workspace }) };
}

/**
 * The places a spelling or a naming job will reach first, as written (no file system call): the
 * workspace and each path named, normalised lexically. `path-worker.ts` answers such a job late at
 * once when one is at or under a place a thread is stuck on. A `realpaths` job: its paths. Empty for any other job.
 */
export function touchedBy(job: PathJob): string[] {
  const ws = typeof job.workspace === "string" ? job.workspace : job.workspace.real;
  if (job.naming !== undefined) return [ws, ...[job.naming.target, job.naming.workspace].filter((p) => p !== undefined)];
  if (job.realpaths !== undefined) return [...job.realpaths];
  if (job.files !== undefined) return job.files.asks.map((a) => a.path);
  if (job.writeFile !== undefined) return [job.writeFile.path];
  if (job.spell === undefined) return [];
  const env = { platform: job.platform, path: pathForPlatform(job.platform) };
  const out = [ws];
  for (const v of rawOf(job.spell.tool, job.spell.input)?.raw ?? []) {
    const p = typeof v === "string" ? cliResolve(v, ws, job.spell.requestHome ?? "", job.platform) : null;
    if (p !== null && env.path.isAbsolute(p)) out.push(p);
  }
  return out;
}

// One path job of the permission engine (#288): the CLI-home guard (`cli-paths.ts`
// `cliHomeVerdict`), its `inventoryWritable` folder (`cli-overlap.ts` `overlapOf` of the
// inventory) and the plan/Q3a write check (`insideAsOpened`), unchanged, as plain data in and out.
// The path worker (`path-worker.ts`) runs it off the event loop; a test's virtual file system (a
// `PathEnv` object, which cannot cross a thread) runs it in-process.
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
// - **Never throws**: anything that does is the deny answer (`DENIED`).
import type { CliHomeRule } from "./cli-home-rule.ts";
import { envOf, type PathEnv } from "./cli-kernel.ts";
import { inventory } from "./cli-inventory.ts";
import { bothSpellings, overlapOf } from "./cli-overlap-core.ts";
import { type CliHomeVerdict, cliHomeVerdict, guardFields, insideAsOpened } from "./cli-paths.ts";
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
/** The same answer for a job past a bound (a deadline, a full queue, a stuck worker; `path-worker.ts`), told from a failure's by identity (`permissions.ts`, `Explained.late`). */
export const LATE: PathAnswer = Object.freeze({ verdict: "unresolvable", inside: false });

const field = (input: unknown, key: string): unknown => (input !== null && typeof input === "object" && !Array.isArray(input) ? (input as Record<string, unknown>)[key] : undefined);
/** A value as it may cross (module docs): a scalar as it is, anything else `{}`. */
const scalar = (v: unknown): unknown => (v === null || (typeof v !== "object" && typeof v !== "function") ? v : {});
const put = (o: Record<string, unknown>, key: string, v: unknown) => {
  if (v !== undefined) o[key] = scalar(v);
};

/** The fields of `input` the guard reads of `tool` (module docs), and nothing else. */
export function guardInput(tool: string, input: unknown): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  if (tool === "apply_patch") {
    const changes = field(input, "changes");
    if (!Array.isArray(changes)) {
      put(out, "changes", changes);
      return out;
    }
    out.changes = changes.map((c) => {
      const change: Record<string, unknown> = {};
      put(change, "path", field(c, "path"));
      const kind = field(c, "kind");
      const move = field(kind, "move_path");
      if (move !== undefined) change.kind = { move_path: scalar(move) };
      return change;
    });
    return out;
  }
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

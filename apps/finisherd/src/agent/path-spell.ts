// A request's paths as the path rules take them (`path-rules.ts` `RequestPaths`, module docs
// "Cost"; #530): the workspace as the CLI's cwd, each path the request names spelled as the CLI
// opens it and as the kernel resolves and walks it (`cli-paths.ts` `spell`), and, for a request
// that binds, what each target resolved to (`path-identity.ts`). Every file system call of a
// decision on the request's own paths is made here, and this runs only in the path worker
// (`path-job.ts`, `path-worker.ts`), never on the event loop: a path on a mount that does not
// answer costs a worker its deadline (the decision fails closed), never a blocked loop. A test's
// virtual file system (a `PathEnv` object) runs it in-process, as every path job.
//
// - **One walk.** The decision takes exactly what this walk visits: there is no probe of whole
//   paths before it, so a link's `..`, a mid-path `..` or the workspace's spelling cannot send the
//   walk somewhere a probe did not cover (#530's three cases).
// - **Paths only, never content:** the input crosses projected onto the fields spelled here
//   (`spellInput`: a read tool's path field and Glob's `pattern`, a write tool's path fields, a
//   patch's `path` and `move_path`), each a scalar or `{}` (`path-job.ts` module docs).
import { oneCheck, type PathEnv } from "./cli-kernel.ts";
import { globRoot, patchPaths, type Spelled, spell } from "./cli-paths.ts";
import { type Decided, decidedOf } from "./path-identity.ts";
import { workspaceCwd, type WorkspaceOf } from "./session-workspace.ts";

/** The read tools and the field holding each one's path (`search`: its root, the workspace without one). */
export const READS: Readonly<Record<string, { readonly field: string; readonly search: boolean }>> = {
  Read: { field: "file_path", search: false },
  workspace_read: { field: "path", search: false },
  Glob: { field: "path", search: true },
  Grep: { field: "path", search: true },
  LS: { field: "path", search: true },
  workspace_list: { field: "path", search: true },
};
/** The write tools' path fields, in order (`permissions.ts` `WRITE_TOOLS`). */
export const WRITE_FIELDS = ["file_path", "notebook_path", "path"] as const;
/** The most targets a request may name and still be lifted (`path-rules.ts` module docs, "The cap"). */
export const MAX_TARGETS = 16;

export const field = (input: unknown, key: string): unknown => (input !== null && typeof input === "object" && !Array.isArray(input) ? (input as Record<string, unknown>)[key] : undefined);
/** A value as it may cross to the worker (module docs): a scalar as it is, anything else `{}`. */
export const scalar = (v: unknown): unknown => (v === null || (typeof v !== "object" && typeof v !== "function") ? v : {});
export const put = (o: Record<string, unknown>, key: string, v: unknown): void => {
  if (v !== undefined) o[key] = scalar(v);
};

/** A patch's input as it crosses (module docs): each change's `path` and `kind.move_path`, nothing else. */
export function patchInput(input: unknown): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  const changes = field(input, "changes");
  if (!Array.isArray(changes)) {
    put(out, "changes", changes);
    return out;
  }
  out.changes = changes.map((c) => {
    const change: Record<string, unknown> = {};
    put(change, "path", field(c, "path"));
    const move = field(field(c, "kind"), "move_path");
    if (move !== undefined) change.kind = { move_path: scalar(move) };
    return change;
  });
  return out;
}

/** The fields of `input` spelled for `tool` (module docs), and nothing else. */
export function spellInput(tool: string, input: unknown): Record<string, unknown> {
  if (tool === "apply_patch") return patchInput(input);
  const read = READS[tool];
  const out: Record<string, unknown> = {};
  for (const k of read === undefined ? WRITE_FIELDS : [read.field, ...(tool === "Glob" ? ["pattern"] : [])]) put(out, k, field(input, k));
  return out;
}

/** The paths a request names (each a list of its spellings), whether it searches, and whether it is capped (never lifted); null: one does not normalise. */
export type Spelling = { readonly targets: readonly (readonly Spelled[])[]; readonly search: boolean; readonly capped?: true } | null;

/** The paths `tool`'s input names as written, and Glob's pattern; how many targets they are; null when it names none. No file system call. */
export function rawOf(tool: string, input: unknown, platform?: NodeJS.Platform): { readonly raw: readonly unknown[]; readonly targets: number; readonly pattern?: string } | null {
  const read = READS[tool];
  if (read === undefined) {
    const raw = tool === "apply_patch" ? patchPaths(input, platform) : [WRITE_FIELDS.map((k) => field(input, k)).find((x) => x !== undefined && x !== null && x !== "")];
    return raw === null ? null : { raw, targets: raw.length };
  }
  const pattern = tool === "Glob" ? field(input, "pattern") : undefined;
  return { raw: [field(input, read.field)], targets: 1, ...(typeof pattern === "string" ? { pattern } : {}) };
}

function spellingOf(tool: string, input: unknown, requestHome: string | undefined, env: PathEnv, cwd: string): Spelling {
  const one = (v: unknown) => (v === undefined || v === null ? null : spell(v, cwd, requestHome, env));
  const read = READS[tool];
  if (read === undefined) {
    const raw = tool === "apply_patch" ? patchPaths(input, env.platform) : [WRITE_FIELDS.map((k) => field(input, k)).find((x) => x !== undefined && x !== null && x !== "")];
    if (raw === null) return null;
    const targets: Spelled[][] = [];
    for (const v of raw) {
      const s = one(v);
      if (s === null) return null;
      targets.push([s]);
    }
    return { targets, search: false };
  }
  const v = field(input, read.field);
  if (!read.search) {
    const s = one(v);
    return s === null ? null : { targets: [[s]], search: false };
  }
  const base = v === undefined || v === null ? spell(cwd, cwd, requestHome, env) : spell(v, cwd, requestHome, env);
  if (base === null) return null;
  const views: Spelled[] = [base];
  if (tool === "Glob") {
    const pattern = field(input, "pattern");
    if (pattern !== undefined) {
      const r = typeof pattern === "string" ? globRoot(pattern, base.cli, cwd, requestHome, env) : null;
      if (r === null) return null;
      views.push(r);
    }
  }
  return { targets: [views], search: true };
}

/** The spelling part of a path job (`path-job.ts`): the request's tool, its input as it crosses (`spellInput`), its `~` and whether it binds. */
export interface SpellJob {
  readonly tool: string;
  readonly input: Record<string, unknown>;
  readonly requestHome?: string;
  readonly bind: boolean;
}

/** What a request's paths resolved to (module docs). */
export interface Resolved {
  readonly spelled: Spelling;
  /** The workspace as the CLI's cwd: the captured real path, or (no sandbox) its spelling's now (`session-workspace.ts`). */
  readonly cwd: string;
  readonly resolved: boolean;
  /** For a request that binds, at most `MAX_TARGETS` targets: what each resolved to, right as spelled. */
  readonly decided?: readonly Decided[];
}

/** The spelling job for `tool`'s request (module docs). */
export function spellJob(tool: string, input: unknown, requestHome: string | undefined, bind: boolean): SpellJob {
  return { tool, input: spellInput(tool, input), ...(requestHome === undefined ? {} : { requestHome }), bind };
}

/** Resolves a request's paths on `fs` (module docs): run by the path worker, as one reading of the file system (`oneCheck`). */
export function resolveRequest(workspace: WorkspaceOf, job: SpellJob, fs: PathEnv): Resolved {
  const env = oneCheck(fs);
  const { cwd, resolved } = workspaceCwd(workspace, env);
  const spelled = spellingOf(job.tool, job.input, job.requestHome, env, cwd);
  // Right as spelled, so the tool is held to what the rules then saw (`path-identity.ts`).
  const decided = job.bind && spelled !== null && spelled.targets.length <= MAX_TARGETS ? spelled.targets.map((views) => decidedOf(views[0]!.real, env)) : undefined;
  return { spelled, cwd, resolved, ...(decided === undefined ? {} : { decided }) };
}

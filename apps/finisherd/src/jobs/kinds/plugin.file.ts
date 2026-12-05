// The `plugin.file` v1 kind (8L Task 4, Decisions 3-4; `fin_plugin_api::protocol::FILE_KIND`):
// one run of a plugin's file command (import, export or publish), on `coldPluginKind`
// (`plugins/host/cold.ts`). Never submittable by RPC (a plugin family's kind cannot opt in):
// `plugin.file.run` (Task 7) submits it in process, through `fileSubmit`.
// - Params `FileRun`, validated by fin-node (`jobhost/plugin_params.rs`) at every submit, its
//   fields by direction. A single execution (Decision 3 as amended 2026-12-01, #937 review):
//   `maxAttempts: 1`, no batch and not resumable (an import commits, a publish sends): a worker
//   crash is `PLUGIN_CRASHED` after the one attempt, a graceful server stop while it runs ends it
//   `interrupted` (`JOB_INTERRUPTED`), a pause lets a running job finish. The persisted
//   `onSucceeded` hook and its restart replay (`rerun: true`) remain. Pool `cpu`, the plugin
//   family's memory.
//   Its time limit is the command's own `timeoutS` (default 600 s), given to the process and
//   enforced on the job (`ColdKindSpec.timeoutOf`), under the kind's ceiling of 3,600 s.
// - `fileSubmit` builds the submit: the job's rights are the invoker's ∩ the plugin's grants,
//   except that an import's or an export's hold no `net` origin and no secret name, whatever the
//   plugin holds (egress is publish's alone), so its `net.fetch` is `EGRESS_DENIED {origin}` and
//   a secret grant is refused before any lookup. The input's source (`input.ts`) is the job's
//   host-only state, never its params.
// - `prepare` (before the process starts) re-checks what a submitter could get wrong: the
//   command is in the plugin's installed manifest (`PLUGIN_NOT_FOUND {plugin, name}`) with the
//   run's direction (`JOB_PARAMS_INVALID {field: direction}`) and, for an input, a type it
//   `accepts` (`FILE_TYPE_REFUSED {accepts}`); an import's or export's rights hold no egress
//   (`JOB_PARAMS_INVALID {field: rights}`); its snapshot is of the job's project and still
//   held as the submit held it (`JOB_PARAMS_INVALID {field: snapshot}`: a hold released, or one
//   of an earlier server process, is never served from the live branch). Then it stages the
//   input into `in/<input.name>` (`stageFileInput`).
// - After the process exited, the answer is read through fin-node's `pluginFileResultCheck`
//   (fin-plugin-api's `FileResult::decode_checked`: `PLUGIN_OUTPUT_INVALID {reason: schema,
//   rule}`, `FILE_OUTPUT_INVALID {file, reason}`) and handed to its direction's handler: an
//   import's commit (Task 5), an export's placement (Task 6), a publish's receipt (Task 10).
//   A direction with no handler yet is `PLUGIN_RUNTIME_UNAVAILABLE {kind: plugin.file, reason:
//   <direction>NotServed}`: the answer is checked, nothing is committed, placed or reported.
//   A restart's re-run of this hook (`rerun`, after a crash between a commit and the job's end)
//   reaches the handler marked so; it must be idempotent by job id (`FileOutputCtx.rerun`).
// - An export's link, hard link or special file in `out/` is refused by 5C before the hook runs;
//   its caller gets the export's own error for it, as the export's check would give it
//   (`plantedOutput`, `jobs/planted.ts`): `FILE_OUTPUT_INVALID {file, reason: link | linked |
//   notRegular | undeclared}`.
import { join } from "node:path";
import type { FinError, JobOwner, JobView } from "@finisher/contracts";
import type { FileCommandContribution, FileDirection, FileResult, FileRun, JobRights, Permission } from "@finisher/core-types";
import { pluginFileResultCheck } from "@finisher/fin-node";
import { Effect } from "effect";
import { finError, toFinError } from "../../errors.ts";
import type { ExportTarget } from "../../plugins/files/export.ts";
import { type FileSource, locationOf, stageFileInput } from "../../plugins/files/input.ts";
import type { HostCalls } from "../../plugins/host/calls.ts";
import { coldPluginKind } from "../../plugins/host/cold.ts";
import type { PluginHost } from "../../plugins/host/processes.ts";
import { type Invoker, type SessionReach, systemInvoker } from "../../plugins/host/rights.ts";
import type { PluginTables } from "../../plugins/tables.ts";
import type { SubmitSpec } from "../api.ts";
import type { KindSpec } from "../kinds.ts";
import { setPlantedReader, setPlantedRollback } from "../planted.ts";
import { installedManifest } from "./analyze.ts";

export const FILE_KIND = "plugin.file";
export const FILE_KIND_VERSION = 1;
/** The longest `timeoutS` a file command may declare (Decision 2). */
export const FILE_TIMEOUT_S = 3600;
/** A file command's `timeoutS` when its manifest names none (Decision 2). */
export const FILE_DEFAULT_TIMEOUT_S = 600;
/**
 * The bounds of the kind's hooks (#938 review rounds 4-5). `onSucceeded`: none. An import's
 * commit runs in it and no timer may interrupt it: it is bounded only by the store, as a
 * command's commit is (`plugin.command.run` commits after its job with no deadline). The engine's
 * cancel and pause return at once for a job in `phase: hooks`; a graceful shutdown awaits the
 * hook; a forced stop leaves the row in `phase: hooks`, whose restart re-runs the handler
 * read-only (`rerun`). `prepare` stages the input (at most 2 GiB copied and hashed) and can stall
 * on a dead mount, in a native call no cancel reaches: 600 s, 2 GiB at about 3.5 MB/s.
 */
export const FILE_HOOK_TIMEOUT_S = { prepare: 600, onSucceeded: Number.POSITIVE_INFINITY } as const;

/** What a direction's handler gets: the job, its checked answer, its `out/` and its command. */
export interface FileOutputCtx {
  readonly job: JobView & { params: FileRun };
  readonly result: FileResult;
  /**
   * The answer as the plugin sent it: `result` is its typed decoding, which drops a key a type
   * does not know, so an import's ops are read strictly from this (Task 5, #938 review).
   */
  readonly sent: unknown;
  /** The submitter's state persisted with the job (`SubmitSpec.host`): its input's location, what an import must find committed, an export's destination. */
  readonly host?: unknown;
  readonly outDir: string;
  readonly command: FileCommandContribution;
  /**
   * A restart runs the handler again for a job whose last run stopped in it (`restart.ts`):
   * what it commits, places or sends may already be done, and the snapshot hold is gone. A
   * handler must then be idempotent by job id (Task 5: an import's commit keyed by the job's id,
   * a no-op answering the earlier commit when it is there; Task 6: a placement already made is
   * answered, never made twice), or refuse.
   */
  readonly rerun: boolean;
  /**
   * The job fails with this before its answer is handled (5C's refusal of its folder,
   * `plantedRollback`): the handler only undoes what an earlier run of it did (an export's
   * placement, #942 review round 3), then fails with it.
   */
  readonly undo?: FinError;
}

export type FileDirectionHandler = (ctx: FileOutputCtx) => Effect.Effect<unknown, FinError>;

export interface FileKindDeps {
  readonly serverData: string;
  /** `<server-data>/jobs` (default). */
  readonly jobsRoot?: string;
  readonly host: Pick<PluginHost, "contextOf"> & { readonly calls: Pick<HostCalls, "isHeld"> };
  readonly tables: Pick<PluginTables, "installedFull">;
  /** Each direction's commit, placement or receipt (Tasks 5, 6, 10); a missing one refuses. */
  readonly directions?: Partial<Record<FileDirection, FileDirectionHandler>>;
}

const paramsInvalid = (field: string, why: string): FinError => finError("JOB_PARAMS_INVALID", `params.${field}: ${why}`, { field }, "file commands are started by the host; report it if it repeats");

/** The file command `name` of the installed plugin of `job.via`, if its manifest declares one. */
function commandOf(d: Pick<FileKindDeps, "serverData" | "tables">, job: Pick<JobView, "via">, name: string): FileCommandContribution | undefined {
  const m = installedManifest(d, job.via?.plugin ?? "") as { readonly contributes?: { readonly fileCommands?: ReadonlyArray<FileCommandContribution> } } | undefined;
  return m?.contributes?.fileCommands?.find((c) => c.name === name);
}

/** Whether `grants` reach the network or a secret (a `net` origin, a secret name). */
const egressOf = (grants: ReadonlyArray<Permission>): boolean => grants.some((g) => (g.perm === "net" && g.origins.length > 0) || (g.perm === "secrets" && g.names.length > 0));

/** `grants` for a run of `direction`: an import's or export's lose every origin and secret name. */
export function fileGrants(direction: FileDirection, grants: ReadonlyArray<Permission>): Permission[] {
  if (direction === "publish") return [...grants];
  return grants.map((g) => (g.perm === "net" ? { ...g, origins: [] } : g.perm === "secrets" ? { ...g, names: [] } : g));
}

/** The job's checks and its staged input, before the process starts (module docs). */
function prepareFile(d: FileKindDeps, jobsRoot: string, job: JobView & { params: FileRun }, host: unknown) {
  return Effect.gen(function* () {
    const p = job.params;
    const plugin = job.via?.plugin ?? "";
    const command = commandOf(d, job, p.command);
    if (command === undefined) return yield* Effect.fail(finError("PLUGIN_NOT_FOUND", `${plugin || "the plugin"} has no file command ${p.command}`, { plugin, name: p.command }));
    if (command.direction !== p.direction) return yield* Effect.fail(paramsInvalid("direction", `is not the direction of ${p.command}`));
    const accepts = command.accepts ?? [];
    if (p.input !== undefined && !accepts.includes(p.input.mediaType)) {
      return yield* Effect.fail(finError("FILE_TYPE_REFUSED", `${p.command} does not accept ${p.input.mediaType}`, { accepts }));
    }
    if (p.direction !== "publish" && egressOf((job.rights as JobRights | undefined)?.grants ?? [])) return yield* Effect.fail(paramsInvalid("rights", "an import or export holds no egress"));
    if (p.snapshot !== undefined) {
      const s = p.snapshot;
      if (s.project !== job.project) return yield* Effect.fail(paramsInvalid("snapshot", "is of another project than the job's"));
      if (!d.host.calls.isHeld(s.held, s.project, s.branch, s.rev)) return yield* Effect.fail(paramsInvalid("snapshot", "is no longer held (run the file command again)"));
    }
    if (p.input !== undefined) {
      const location = locationOf(host);
      if (location === undefined) return yield* Effect.fail(paramsInvalid("input", "has no source the host resolved"));
      yield* stageFileInput(location, join(jobsRoot, job.id, "in"), p.input, accepts);
    }
    return {};
  });
}

/** The checked answer handed to its direction's handler (module docs). */
function outputOf(d: FileKindDeps, job: JobView & { params: FileRun }, result: unknown, outDir: string, rerun: boolean, host: unknown) {
  return Effect.gen(function* () {
    const command = commandOf(d, job, job.params.command);
    if (command === undefined) return yield* Effect.fail(finError("PLUGIN_NOT_FOUND", `${job.via?.plugin ?? "the plugin"} has no file command ${job.params.command}`, { plugin: job.via?.plugin ?? "", name: job.params.command }));
    const checked = yield* Effect.try({ try: () => pluginFileResultCheck(result, job.params, command.produces ?? []), catch: toFinError });
    const handler = d.directions?.[checked.direction];
    if (handler === undefined) {
      return yield* Effect.fail(finError("PLUGIN_RUNTIME_UNAVAILABLE", `this server does not ${checked.direction} through file commands yet`, { kind: FILE_KIND, reason: `${checked.direction}NotServed` }));
    }
    return yield* handler({ job, result: checked, sent: result, outDir, command, rerun, ...(host === undefined ? {} : { host }) });
  });
}

/** A plain output name (fin-plugin-api's `file_name_ok`, but for Windows' device names). */
const PLAIN = /^(?!\.)[A-Za-z0-9._-]{1,128}$/u;

/** 5C's refusal of an export's `out/` entry as the export's `FILE_OUTPUT_INVALID` (module docs). */
export function plantedOutput(e: FinError, job: JobView, result: unknown): FinError | undefined {
  if ((job.params as Partial<FileRun> | undefined)?.direction !== "export" || e.code !== "JOB_FAILED") return undefined;
  const d = e.details as { readonly file?: unknown; readonly problem?: unknown } | undefined;
  if (typeof d?.file !== "string" || !d.file.startsWith("out/")) return undefined;
  const [name = "", ...below] = d.file.slice("out/".length).split("/");
  if (name === "") return undefined;
  const files = (result as { readonly files?: unknown } | null | undefined)?.files;
  const declared = Array.isArray(files) && files.some((f: unknown) => (f as { readonly name?: unknown } | null)?.name === name);
  const reason = !declared ? "undeclared" : below.length > 0 ? "notRegular" : d.problem === "link" ? "link" : d.problem === "hardLink" ? "linked" : "notRegular";
  return finError("FILE_OUTPUT_INVALID", "an output of the export is not what the host accepts", { file: PLAIN.test(name) ? name : "#out", reason }, "the plugin's export wrote other files than it declared; report it to its author");
}

/** `plugin.file` v1. */
export function fileKind(d: FileKindDeps): KindSpec<FileRun, unknown> {
  setPlantedReader(FILE_KIND, plantedOutput);
  // 5C's refusal comes before the handler (a re-run's `out/` changed since an earlier run placed
  // files): the export still undoes what it placed (#942 review round 3).
  setPlantedRollback(FILE_KIND, (undo, at) => {
    const job = at.job as JobView & { params: FileRun };
    const handler = d.directions?.export;
    if (job.params?.direction !== "export" || handler === undefined) return Effect.void;
    const command = commandOf(d, job, job.params.command) ?? ({ name: job.params.command, direction: "export" } as FileCommandContribution);
    const result = { direction: "export", files: [] } as unknown as FileResult;
    return handler({ job, result, sent: at.result, outDir: join(at.dir, "out"), command, rerun: at.rerun, undo, ...(at.host === undefined ? {} : { host: at.host }) }).pipe(Effect.ignore);
  });
  const jobsRoot = d.jobsRoot ?? join(d.serverData, "jobs");
  return coldPluginKind<FileRun, unknown>({
    kind: FILE_KIND,
    version: FILE_KIND_VERSION,
    timeoutS: FILE_TIMEOUT_S,
    // Decision 3: the command's own limit is the job's (its process is told it and stopped at it).
    timeoutOf: (p, job) => commandOf(d, job, p.command)?.timeoutS ?? FILE_DEFAULT_TIMEOUT_S,
    maxAttempts: 1,
    hookTimeoutS: FILE_HOOK_TIMEOUT_S,
    defaultPriority: "normal",
    resources: ["cpu"],
    // No batch, not resumable (#937): a batch item outstanding would make the job resumable, and
    // a graceful stop or a pause would run its plugin again. As it is, a stop while it runs ends
    // it `interrupted` (`JOB_INTERRUPTED`), a pause lets it finish, a crash fails it.
    jobsRoot,
    contextOf: (job, o) => d.host.contextOf(job, o),
    prepareCold: (job, ctx) => prepareFile(d, jobsRoot, job, ctx.host),
    onOutput: ({ job, result, outDir, rerun, host }) => outputOf(d, job, result, outDir, rerun, host),
  });
}

export interface FileSubmit {
  /** The job's owner: the run's invoker. */
  readonly owner: JobOwner;
  /** The invoker's reach: required for any owner but `system` (whose default is `systemInvoker(owner.id)`). */
  readonly invoker?: Invoker;
  /** An agent session's branch reach (`sessionReach`). */
  readonly sessionRoot?: SessionReach;
  /** The command's plugin and the grants its owner approved. */
  readonly plugin: { readonly id: string; readonly version: string; readonly grants: ReadonlyArray<Permission> };
  readonly run: FileRun;
  /** Where the input lies (`resolveFileSource`): an import's and a publish's. */
  readonly location?: FileSource;
  /** Where an export's files go (`exportTarget`). */
  readonly out?: ExportTarget;
  readonly project?: string;
}

/** The submit of a file command's run (module docs). */
export function fileSubmit(host: Pick<PluginHost, "rightsOf">, s: FileSubmit): SubmitSpec {
  // Rights are their owner's (`submit.ts`): only the host's own work may default to `system`'s.
  if (s.invoker === undefined && s.owner.kind !== "system") throw finError("INVALID_REQUEST", "a file command's run names its invoker", { field: "invoker", kind: FILE_KIND });
  const invoker = s.invoker ?? systemInvoker(s.owner.id);
  return {
    kind: FILE_KIND,
    params: s.run,
    via: { plugin: `${s.plugin.id}@${s.plugin.version}` },
    rights: host.rightsOf(invoker, fileGrants(s.run.direction, s.plugin.grants), s.sessionRoot),
    ...(s.location === undefined && s.out === undefined ? {} : { host: { ...(s.location === undefined ? {} : { location: s.location }), ...(s.out === undefined ? {} : { out: s.out }) } }),
    ...(s.project === undefined ? {} : { project: s.project }),
  };
}

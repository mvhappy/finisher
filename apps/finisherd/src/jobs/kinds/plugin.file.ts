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
import { join } from "node:path";
import type { FinError, JobOwner, JobView } from "@finisher/contracts";
import type { FileCommandContribution, FileDirection, FileResult, FileRun, JobRights, Permission } from "@finisher/core-types";
import { pluginFileResultCheck } from "@finisher/fin-node";
import { Effect } from "effect";
import { finError, toFinError } from "../../errors.ts";
import { type FileSource, locationOf, stageFileInput } from "../../plugins/files/input.ts";
import type { HostCalls } from "../../plugins/host/calls.ts";
import { coldPluginKind } from "../../plugins/host/cold.ts";
import type { PluginHost } from "../../plugins/host/processes.ts";
import { type Invoker, type SessionReach, systemInvoker } from "../../plugins/host/rights.ts";
import type { PluginTables } from "../../plugins/tables.ts";
import type { SubmitSpec } from "../api.ts";
import type { KindSpec } from "../kinds.ts";
import { installedManifest } from "./analyze.ts";

export const FILE_KIND = "plugin.file";
export const FILE_KIND_VERSION = 1;
/** The longest `timeoutS` a file command may declare (Decision 2). */
export const FILE_TIMEOUT_S = 3600;
/** A file command's `timeoutS` when its manifest names none (Decision 2). */
export const FILE_DEFAULT_TIMEOUT_S = 600;
/**
 * The bound of an import's work before its store call (`plugins/files/run.ts`): the chain's
 * stages, the commit gate and the branch lock, all interruptible, so nothing is written when it
 * falls due.
 */
export const FILE_PRE_WRITE_S = 120;
/**
 * The bound of `onSucceeded` (#938 review round 3): an import's store write runs in it and is
 * uninterruptible, so a bound that fell due during it would end the job `JOB_TIMEOUT` (answered
 * `PLUGIN_TIMEOUT`) while its commit lands. Before the write the handler's work is bounded by
 * `FILE_PRE_WRITE_S`; the write is one store call (an SQLite transaction under a 5 s busy
 * timeout, and fin-core's apply and rebase of one transaction: seconds); the record lookup after
 * a failed call is one read. The kind's own ceiling, 3,600 s, is far past their sum, so this
 * bound cannot fall due while a write is in flight.
 */
export const FILE_HOOK_TIMEOUT_S = FILE_TIMEOUT_S;

/** What a direction's handler gets: the job, its checked answer, its `out/` and its command. */
export interface FileOutputCtx {
  readonly job: JobView & { params: FileRun };
  readonly result: FileResult;
  /**
   * The answer as the plugin sent it: `result` is its typed decoding, which drops a key a type
   * does not know, so an import's ops are read strictly from this (Task 5, #938 review).
   */
  readonly sent: unknown;
  /** The submitter's state persisted with the job (`SubmitSpec.host`): its input's location, and what an import must find committed. */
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
  /** The bound of its `onSucceeded` (`FILE_HOOK_TIMEOUT_S` when unset). */
  readonly hookTimeoutS?: number;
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

/** `plugin.file` v1. */
export function fileKind(d: FileKindDeps): KindSpec<FileRun, unknown> {
  const jobsRoot = d.jobsRoot ?? join(d.serverData, "jobs");
  return coldPluginKind<FileRun, unknown>({
    kind: FILE_KIND,
    version: FILE_KIND_VERSION,
    timeoutS: FILE_TIMEOUT_S,
    // Decision 3: the command's own limit is the job's (its process is told it and stopped at it).
    timeoutOf: (p, job) => commandOf(d, job, p.command)?.timeoutS ?? FILE_DEFAULT_TIMEOUT_S,
    maxAttempts: 1,
    hookTimeoutS: d.hookTimeoutS ?? FILE_HOOK_TIMEOUT_S,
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
    ...(s.location === undefined ? {} : { host: { location: s.location } }),
    ...(s.project === undefined ? {} : { project: s.project }),
  };
}

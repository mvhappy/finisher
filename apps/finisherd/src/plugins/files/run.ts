// A file command's run (8L Tasks 5-7; Decisions 3-5). `plugin.file.run` (Task 7) resolves the
// name, checks the arguments and the source (`input.ts`), then runs it here. Import half (Task 5):
// 1. the job's rights are the invoker's ∩ the plugin's grants without egress (`fileGrants`); an
//    import that could never commit (no `project:write` grant, or an invoker without
//    `project.write`) is refused before anything is read or run (`PLUGIN_PERMISSION_DENIED`);
// 2. the input is measured (`FILE_TYPE_REFUSED`, `FILE_INPUT_TOO_LARGE`), the branch resolved and
//    checked against an agent's reach, and its snapshot read **now** and held for the run
//    (`HostCalls.hold`), as `plugin.command.run` holds a command's: the plugin reads it by
//    `project.snapshot`, and it is the transaction's base;
// 3. a `plugin.file` job owned by the invoker runs the command (`fileSubmit`); the run waits for it
//    and cancels it at the command's own timeout (`PLUGIN_TIMEOUT`, counted from the submit) or
//    when the caller goes away;
// 4. the kind's import handler (`directions.import`, after the process exited) commits the answer's
//    `Import.tx` exactly as a command's `CommandOut::Tx` (`commit-tx.ts`): checked by fin-core
//    against the held snapshot (`PLUGIN_TX_INVALID`), committed through the chain's `tx.commit`
//    as the live invoker, rebased by fin-core, an empty transaction a no-op, a dry run planned
//    only. The handler finds its run by the hold the job's `FileRun.snapshot.held` names (known
//    before the submit, so a job that ends at once still finds it); the job's answer is the run's.
// The import's txId is its job's id: a restart's re-run of the handler (`rerun`, its run and hold
// gone) never commits; it answers the commit that txId names (`tx.get`), an empty transaction's
// no-op, or refuses (`JOB_PARAMS_INVALID {field: snapshot}`: run the import again). A handler with
// no live run (the caller went away as the job ended) does the same.
// Export half (Task 6, Decision 6): the job's rights are the invoker's ∩ the plugin's grants
// without egress, and need `project:read` (`PLUGIN_PERMISSION_DENIED`); the destination is
// checked before anything runs (`export.ts`' `exportTarget`: `EXPORT_DESTINATION`, an agent's
// `PATH_NOT_ALLOWED`) and travels in the job's host state; the branch's snapshot is held as an
// import's is; the kind's export handler places the outputs (`placeExport`) and its answer,
// `FileExported`, is the run's.
import { type FinError, isAgentSession, type JobView, type Principal, samePrincipal } from "@finisher/contracts";
import type { FileCommandContribution, FileExported, FileRun, JobRights, Permission, PluginCommandRunResult } from "@finisher/core-types";
import { Effect, Exit } from "effect";
import { branchNotAllowed } from "../../chain/fixes.ts";
import { finError } from "../../errors.ts";
import type { JobEngine } from "../../jobs/api.ts";
import { FILE_DEFAULT_TIMEOUT_S, type FileDirectionHandler, type FileOutputCtx, fileGrants, fileSubmit } from "../../jobs/kinds/plugin.file.ts";
import type { ProjectRegistryShape } from "../../projects.ts";
import { type HostCalls, type Pinned, pinOf } from "../host/calls.ts";
import { asError } from "../host/command-run.ts";
import type { HostCommit } from "../host/commit-channel.ts";
import { checkOutcome, type CommitAsInvoker, commitTx } from "../host/commit-tx.ts";
import { principalClass } from "../host/keys.ts";
import type { PluginHost } from "../host/processes.ts";
import { checkBranch, type ReachDeps } from "../host/reach.ts";
import { requirePermission, type SessionReach } from "../host/rights.ts";
import { type ExportHooks, exportTarget, placeExport } from "./export.ts";
import { type FileSource, measureFileInput } from "./input.ts";

export interface FileRunDeps {
  readonly host: Pick<PluginHost, "rightsOf"> & {
    readonly calls: Pick<HostCalls, "hold">;
    /** The branch reach of the host's calls (`checkBranch`); unset until the host serves them. */
    reach?(): Pick<ReachDeps, "subtree"> | undefined;
    /** The known roots of a project's text (#697); the host's folders alone without it. */
    rootsOf?(projectId: string): readonly string[];
  };
  readonly engine: Pick<JobEngine, "submit" | "wait" | "cancel">;
  readonly projects: Pick<ProjectRegistryShape, "resolveBranch" | "snapshot" | "txGet"> & { readonly dirOf?: ProjectRegistryShape["dirOf"] };
  /** The author the invoker's records carry (the chain stamps a credential's own anyway). */
  readonly authorOf: (p: Principal) => string;
  /** An agent session's reach (`sessionReach`). */
  readonly sessionRootOf?: (p: Principal) => SessionReach | undefined;
  /** An `agent` or `mcp` invoker's read cursor on a branch id, read at invoke. */
  readonly seenOf?: (p: Principal, projectId: string, branch: string) => HostCommit["seen"];
  /** The server's data: no export is placed in it, and its commit temporaries are recorded there. */
  readonly serverData?: string;
  /** The start-up sweep of export commit temporaries, awaited before an export's record changes. */
  readonly swept?: PromiseLike<unknown>;
  /** Test seams of an export's placement. */
  readonly exportHooks?: ExportHooks;
}

export interface FileImportRequest {
  readonly projectId: string;
  /** Default `main`. */
  readonly branch?: string;
  /** The command's plugin and the grants its owner approved. */
  readonly plugin: { readonly id: string; readonly version: string; readonly grants: ReadonlyArray<Permission> };
  /** The import command, as its installed manifest declares it. */
  readonly command: FileCommandContribution;
  /** The arguments, already checked against the command's schema. */
  readonly args: unknown;
  /** Where the input lies, resolved for the invoker (`resolveFileSource`). */
  readonly source: FileSource;
  readonly dryRun?: boolean;
  /** The invoker's own `tx.commit`, on its connection (`command-rpc.ts`' `CommitAsInvoker`). */
  readonly commit: CommitAsInvoker;
}

export interface FileExportRequest {
  readonly projectId: string;
  /** Default `main`. */
  readonly branch?: string;
  readonly plugin: { readonly id: string; readonly version: string; readonly grants: ReadonlyArray<Permission> };
  readonly command: FileCommandContribution;
  readonly args: unknown;
  /** A folder for the files (absolute, or relative to the project folder; Decision 6). */
  readonly out?: string;
}

/** A run waiting for its job's answer, by the hold its job names. */
interface Live {
  readonly owner: { readonly kind: string; readonly id: string };
  readonly name: string;
  readonly projectId: string;
  readonly branch: string;
  readonly pin: Pinned;
  readonly rights: JobRights;
  readonly via: { readonly plugin: string; readonly command: string };
  readonly author: string;
  readonly dryRun: boolean;
  readonly seenAt?: HostCommit["seen"];
  readonly commit: CommitAsInvoker;
}

const fileTimeout = (name: string, timeoutS: number): FinError =>
  finError("PLUGIN_TIMEOUT", `${name} did not finish within ${timeoutS} s`, { name, timeoutS }, "Run it again; if it keeps timing out, its plugin is too slow for this file.");

export function makeFileRun(d: FileRunDeps) {
  const live = new Map<string, Live>();

  /** The job's answer: run once, cancelled unless it ended (its timeout, a failed wait, the caller gone). */
  const runJob = (principal: Principal, name: string, timeoutS: number, submit: Parameters<JobEngine["submit"]>[1]): Effect.Effect<unknown, FinError> =>
    Effect.acquireUseRelease(
      d.engine.submit({ kind: principal.kind as JobView["owner"]["kind"], id: principal.id }, submit),
      (job) =>
        Effect.gen(function* () {
          const ended = yield* d.engine.wait([job.id], { timeoutMs: timeoutS * 1000 }).pipe(Effect.catchIf((e) => e.code === "WAIT_TIMEOUT", () => Effect.fail(fileTimeout(name, timeoutS))));
          const done = ended[0];
          if (done === undefined) return yield* Effect.fail(finError("INTERNAL", "the file command's job vanished", { job: job.id }));
          if (done.state === "succeeded") return done.result as unknown;
          if (done.error !== undefined) return yield* Effect.fail(asError(done.error, principalClass(principal) === "person"));
          return yield* Effect.fail(finError("JOB_CANCELLED", `${name} was cancelled`, { name, job: job.id }));
        }),
      (job, exit) => (Exit.isSuccess(exit) ? Effect.void : Effect.ignore(d.engine.cancel(job.id))),
    );

  /** The branch `branchName` resolved, checked against an agent's reach, and its snapshot read now. */
  const branchSnapshot = (rights: JobRights, projectId: string, branchName: string): Effect.Effect<{ readonly branch: string; readonly pin: Pinned }, FinError> =>
    Effect.gen(function* () {
      const branch = yield* d.projects.resolveBranch(projectId, branchName);
      // An agent's rights reach its session's subtree: another branch is refused before its
      // snapshot is read or a job runs, as `plugin.command.run` refuses it.
      if (rights.branch != null || isAgentSession(rights.principal)) {
        const reach = d.host.reach?.();
        if (reach === undefined) return yield* Effect.fail(finError("PLUGIN_RUNTIME_UNAVAILABLE", "this server does not run file commands", {}));
        yield* checkBranch(rights, projectId, branch, reach).pipe(Effect.catchIf((e) => e.code === "BRANCH_NOT_ALLOWED", () => Effect.fail(branchNotAllowed("plugin.file.run", branchName))));
      }
      const snap = yield* d.projects.snapshot(projectId, branch);
      return { branch, pin: d.host.rootsOf === undefined ? pinOf(snap) : pinOf(snap, d.host.rootsOf(projectId)) };
    });

  /** An import of `r.command` as `principal` (module docs). */
  const runImport = (principal: Principal, r: FileImportRequest): Effect.Effect<PluginCommandRunResult, FinError> =>
    Effect.gen(function* () {
      const name = `plugin:${r.plugin.id}/${r.command.name}`;
      const sessionRoot = d.sessionRootOf?.(principal);
      const invoker = { kind: principal.kind, id: principal.id, scopes: principal.scopes, projects: principal.projects };
      const rights = d.host.rightsOf(invoker, fileGrants("import", r.plugin.grants), sessionRoot);
      const denied = requirePermission(rights, "project:write");
      if (denied !== undefined) return yield* Effect.fail(denied);
      const input = yield* measureFileInput(r.source, r.command.accepts ?? []);
      const { branch, pin } = yield* branchSnapshot(rights, r.projectId, r.branch ?? "main");
      const seenAt = d.seenOf?.(principal, r.projectId, branch);
      const via = { plugin: `${r.plugin.id}@${r.plugin.version}`, command: r.command.name };
      return yield* Effect.acquireUseRelease(
        Effect.sync(() => {
          const held = d.host.calls.hold(r.projectId, branch, pin);
          live.set(held.id, { owner: { kind: principal.kind, id: principal.id }, name, projectId: r.projectId, branch, pin, rights, via, author: d.authorOf(principal), dryRun: r.dryRun === true, ...(seenAt === undefined ? {} : { seenAt }), commit: r.commit });
          return held;
        }),
        (held) =>
          Effect.gen(function* () {
            const run: FileRun = { command: r.command.name, direction: "import", args: r.args as FileRun["args"], input, snapshot: { project: r.projectId, branch, rev: pin.rev, held: held.id } };
            const submit = fileSubmit(d.host, { owner: { kind: principal.kind as JobView["owner"]["kind"], id: principal.id }, invoker, ...(sessionRoot === undefined ? {} : { sessionRoot }), plugin: r.plugin, run, location: r.source, project: r.projectId });
            const answer = yield* runJob(principal, name, r.command.timeoutS ?? FILE_DEFAULT_TIMEOUT_S, { ...submit, priority: "interactive" });
            return answer as PluginCommandRunResult;
          }),
        (held) =>
          Effect.sync(() => {
            live.delete(held.id);
            held.release();
          }),
      );
    });

  /** The answer of an import whose run is gone: the commit its txId names, or a refusal. */
  const answered = (ctx: FileOutputCtx, ops: ReadonlyArray<unknown>): Effect.Effect<PluginCommandRunResult, FinError> =>
    Effect.gen(function* () {
      const rev = ctx.job.params.snapshot?.rev ?? 0;
      if (ops.length === 0) return { outcome: "data", rev, ops: [] } satisfies PluginCommandRunResult;
      const project = ctx.job.project ?? "";
      const got = project === "" ? null : yield* d.projects.txGet(project, ctx.job.id);
      if (got !== null && "tx" in got && got.tx.txId === ctx.job.id) return { outcome: got.rev === rev + 1 ? "accepted" : "rebased", txId: got.tx.txId, rev: got.rev } satisfies PluginCommandRunResult;
      return yield* Effect.fail(finError("JOB_PARAMS_INVALID", "params.snapshot: is no longer held (run the file command again)", { field: "snapshot" }, "file commands are started by the host; report it if it repeats"));
    });

  /** The kind's import handler (module docs, step 4). */
  const importDirection: FileDirectionHandler = (ctx) =>
    Effect.gen(function* () {
      if (ctx.result.direction !== "import") return yield* Effect.fail(finError("INTERNAL", "an import handler got another direction's answer", { direction: ctx.result.direction }));
      const tx = ctx.result.tx;
      const held = ctx.job.params.snapshot?.held;
      const run = held === undefined ? undefined : live.get(held);
      const owner = ctx.job.owner;
      if (ctx.rerun || run === undefined || !samePrincipal(run.owner, owner) || run.projectId !== ctx.job.project) return yield* answered(ctx, tx.ops);
      const checked = yield* checkOutcome(run.name, run.pin, { kind: "tx", ...tx }, { txId: ctx.job.id, author: run.author, branch: run.branch, baseRev: run.pin.rev, via: run.via });
      if (checked.kind !== "tx") return yield* Effect.fail(finError("INTERNAL", "an import's answer is not a transaction", {}));
      const committed = yield* commitTx(run.commit, { projectId: run.projectId, tx: checked.tx, pin: run.pin, rights: run.rights, via: run.via, dryRun: run.dryRun, ...(run.seenAt === undefined ? {} : { seenAt: run.seenAt }) });
      return committed.result;
    });

  /** An export of `r.command` as `principal` (module docs, export half). */
  const runExport = (principal: Principal, r: FileExportRequest): Effect.Effect<FileExported, FinError> =>
    Effect.gen(function* () {
      const name = `plugin:${r.plugin.id}/${r.command.name}`;
      const sessionRoot = d.sessionRootOf?.(principal);
      const invoker = { kind: principal.kind, id: principal.id, scopes: principal.scopes, projects: principal.projects };
      const rights = d.host.rightsOf(invoker, fileGrants("export", r.plugin.grants), sessionRoot);
      const denied = requirePermission(rights, "project:read");
      if (denied !== undefined) return yield* Effect.fail(denied);
      const serverData = d.serverData;
      if (serverData === undefined) return yield* Effect.fail(finError("PLUGIN_RUNTIME_UNAVAILABLE", "this server does not run file exports", { kind: "plugin.file", reason: "exportNotServed" }));
      const projectDir = d.projects.dirOf?.(r.projectId);
      if (projectDir === undefined) return yield* Effect.fail(finError("PROJECT_NOT_FOUND", `project ${r.projectId} is not open`, { projectId: r.projectId }));
      const out = yield* exportTarget({ principal, projectDir, pluginId: r.plugin.id, ...(r.out === undefined ? {} : { out: r.out }), protect: [serverData] });
      const { branch, pin } = yield* branchSnapshot(rights, r.projectId, r.branch ?? "main");
      return yield* Effect.acquireUseRelease(
        Effect.sync(() => d.host.calls.hold(r.projectId, branch, pin)),
        (held) =>
          Effect.gen(function* () {
            const run: FileRun = { command: r.command.name, direction: "export", args: r.args as FileRun["args"], snapshot: { project: r.projectId, branch, rev: pin.rev, held: held.id } };
            const owner = { kind: principal.kind as JobView["owner"]["kind"], id: principal.id };
            const submit = fileSubmit(d.host, { owner, invoker, ...(sessionRoot === undefined ? {} : { sessionRoot }), plugin: r.plugin, run, out, project: r.projectId });
            return (yield* runJob(principal, name, r.command.timeoutS ?? FILE_DEFAULT_TIMEOUT_S, { ...submit, priority: "interactive" })) as FileExported;
          }),
        (held) => Effect.sync(() => held.release()),
      );
    });

  /** The kind's export handler: the outputs placed (`placeExport`). */
  const exportDirection: FileDirectionHandler = (ctx) =>
    d.serverData === undefined ? Effect.fail(finError("PLUGIN_RUNTIME_UNAVAILABLE", "this server does not run file exports", { kind: "plugin.file", reason: "exportNotServed" })) : placeExport({ serverData: d.serverData, ...(d.swept === undefined ? {} : { swept: d.swept }), ...(d.exportHooks === undefined ? {} : { hooks: d.exportHooks }) }, ctx);

  return { runImport, runExport, directions: { import: importDirection, export: exportDirection } };
}

export type FileRunner = ReturnType<typeof makeFileRun>;

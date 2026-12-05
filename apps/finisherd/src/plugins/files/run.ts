// A file command's run (8L Tasks 5-7; Decisions 3-5). `plugin.file.run` (Task 7) resolves the
// name, checks the arguments and the source (`input.ts`), then runs it here. Import half (Task 5):
// 1. the job's rights are the invoker's ∩ the plugin's grants without egress (`fileGrants`); an
//    import that could never commit (no `project:write` grant, or an invoker without
//    `project.write`) is refused before anything is read or run (`PLUGIN_PERMISSION_DENIED`);
// 2. the input is measured (`FILE_TYPE_REFUSED`, `FILE_INPUT_TOO_LARGE`), the branch resolved and
//    checked against an agent's reach, and its snapshot read **now** and held for the run
//    (`HostCalls.hold`), as `plugin.command.run` holds a command's: the plugin reads it by
//    `project.snapshot`, and it is the transaction's base;
// 3. a `plugin.file` job owned by the invoker runs the command (`fileSubmit`), its host state
//    holding what its commit must be (`ImportExpected`: the author, the branch id, `via`). The
//    run's deadline (the command's own timeout, counted from the submit) bounds only the
//    plugin's run. The run and the job's hook share two flags (`Arm`): the handler, in one
//    synchronous step right before the store call, refuses (`JOB_CANCELLED`) when the run
//    disarmed it, else marks it `writing`. Whenever the run would answer anything but the job's
//    end (its deadline, a failed wait, the caller gone), it first looks, in one synchronous step:
//    with a write started it waits for the job's end with no bound (the write is finite) and
//    answers it; else it disarms the import, which can then never commit, and answers its error
//    (`PLUGIN_TIMEOUT` at the deadline), so an error is always safe to retry. The job's cancel is
//    fired, never awaited (a worker that ignores it cannot hold the run or its snapshot). A
//    cancel the engine asked before the hooks refuses the import too (`cancelRequested`: a
//    worker that answers in its cancel's grace). A wait that dies (a defect) is a failed wait.
//    The store write runs inside the job's `onSucceeded` hook, which no timer bounds
//    (`FILE_HOOK_TIMEOUT_S`), so the job's end is always the write's outcome. The held snapshot
//    and the run's entry go when the run answers (`runJob`'s release): with a write started that
//    is once the job ended; a disarmed run lets them go while its job may still run (a worker in
//    its cancel's grace, a job its failed cancel left queued), which can then never commit;
// 4. the kind's import handler (`directions.import`, after the process exited) commits the
//    answer's `Import.tx` exactly as a command's `CommandOut::Tx` (`commit-tx.ts`): read from the
//    answer as the plugin sent it (`FileOutputCtx.sent`), so an op key fin-core does not know is
//    refused as for a command, checked by fin-core against the held snapshot
//    (`PLUGIN_TX_INVALID`), committed through the chain's `tx.commit` as the live invoker,
//    rebased by fin-core, an empty transaction a no-op, a dry run planned only. The handler finds
//    its run by the hold the job's `FileRun.snapshot.held` names (known before the submit, so a
//    job that ends at once still finds it); the job's answer is the run's.
// A failure of the commit call is not proof that nothing was written (the edit persists, then a
// kept invoker's read cursor fails to move): the record under the job's txId is looked up, and
// the answer is that record only when it is the import's own; a foreign record, none, or a
// lookup that fails keeps the refusal as it was.
// The import's txId is its job's id. The store answers a txId already committed with that record,
// so a record is the import's only when its author, branch and `via` are the expected ones;
// any other is `IDEM_KEY_REUSED {txId, rev}`, never the import's success; a dry run's plan that
// the store answered with a record already under that id (`deduped`) is refused alike. A restart's re-run of
// the handler (`rerun`, its run and hold gone) never commits: it answers only from a commit
// record that is the import's (`tx.get`); anything else (no record, an empty or dry run, whose
// checked answer was never kept) is refused as a lost hold (`JOB_PARAMS_INVALID {field:
// snapshot}`: run the import again). A handler with no live run (the caller went away as the job
// ended) does the same.
// Export half (Task 6, Decision 6): the job's rights are the invoker's ∩ the plugin's grants
// without egress, and need `project:read` (`PLUGIN_PERMISSION_DENIED`); the destination is
// checked before anything runs (`export.ts`' `exportTarget`: `EXPORT_DESTINATION`, an agent's
// `PATH_NOT_ALLOWED`) and travels in the job's host state; the branch's snapshot is held as an
// import's is; the job runs as an import's does (`runJob`), carrying its call's egress decision
// as an import's (`FileExportRequest.decided`: drift checked first, the grant spent at the submit,
// `host.egress`); the kind's export handler places the outputs (`placeExport`) and its answer,
// `FileExported`, is the run's.
import { actsForAgent, FinError, isAgentSession, type JobView, type Principal, samePrincipal } from "@finisher/contracts";
import type { CommittedTx, FileCommandContribution, FileExported, FileRun, JobRights, Permission, PluginCommandRunResult } from "@finisher/core-types";
import { Effect, Exit } from "effect";
import { branchNotAllowed } from "../../chain/fixes.ts";
import { finError, toFinError } from "../../errors.ts";
import type { JobEngine } from "../../jobs/api.ts";
import { FILE_DEFAULT_TIMEOUT_S, type FileDirectionHandler, type FileOutputCtx, fileGrants, fileSubmit } from "../../jobs/kinds/plugin.file.ts";
import type { ProjectRegistryShape } from "../../projects.ts";
import { type HostCalls, type Pinned, pinOf } from "../host/calls.ts";
import { drift, grantsDigest, type RunAuthorization } from "../../agent/egress-authorization.ts";
import { type DataCaller, dataScrubber, errorForAgent } from "../host/command-data.ts";
import { asError, type RunDecision } from "../host/command-run.ts";
import { hostRoots } from "../host/log.ts";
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
  readonly engine: Pick<JobEngine, "submit" | "wait" | "get" | "cancel" | "cancelRequested">;
  readonly projects: Pick<ProjectRegistryShape, "resolveBranch" | "snapshot" | "txGet"> & { readonly dirOf?: ProjectRegistryShape["dirOf"] };
  /** The author the invoker's records carry (the chain stamps a credential's own anyway). */
  readonly authorOf: (p: Principal) => string;
  /** An agent session's reach (`sessionReach`). */
  readonly sessionRootOf?: (p: Principal) => SessionReach | undefined;
  /** An `agent` or `mcp` invoker's read cursor on a branch id, read at invoke. */
  readonly seenOf?: (p: Principal, projectId: string, branch: string) => HostCommit["seen"];
  /** The pause before the run waits again for a writing job whose wait failed (`ENDING_RETRY_MS` by default; tests inject theirs). */
  readonly waitAgainAfter?: () => Effect.Effect<void>;
  /** The server's data: no export is placed in it, and its commit temporaries are recorded there. */
  readonly serverData?: string;
  /** The start-up sweep of export commit temporaries, awaited before an export's record changes. */
  readonly swept?: PromiseLike<unknown>;
  /** Test seams of an export's placement. */
  readonly exportHooks?: ExportHooks;
  /** Told what an export's undo leaves that it cannot prove its own. */
  readonly log?: (message: string) => void;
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
  /**
   * What the command rules decided for this call (8J Task 4 review, `egress-authorization.ts`),
   * as `plugin.command.run` gets it: the plugin is checked again before any job (`drift`), the
   * call's one-time grant is spent at the submit, the job carries the decision (`host.egress`)
   * and its own commit the run's `RunAuthorization`.
   */
  readonly decided?: RunDecision;
  /** Who asks (`callerOf`): an agent caller gets M2-scrubbed errors (`errorForAgent`). */
  readonly caller?: DataCaller;
  /** Called with the measured input byte size before the job runs, for diagnostics (`plugin.file`). */
  readonly onMeasured?: (bytes: number) => void;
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
  /** The folders the caller may write in (`ExportTargetRequest.roots`); absent: any. */
  readonly roots?: ReadonlyArray<string>;
  /**
   * What the command rules decided for this call, as for an import (`FileImportRequest.decided`):
   * the plugin is checked again before any job (`drift`), the call's one-time grant is spent at
   * the submit and the job carries the decision (`host.egress`). An export commits nothing.
   */
  readonly decided?: RunDecision;
  /** Who asks (`callerOf`): an agent caller gets M2-scrubbed errors (`errorForAgent`). */
  readonly caller?: DataCaller;
}

/** What an import's commit must be, kept in its job's host state (`SubmitSpec.host.import`). */
interface ImportExpected {
  readonly author: string;
  /** The branch's id. */
  readonly branch: string;
  readonly via: { readonly plugin: string; readonly command: string };
}

/** The expected commit a job's host state holds, if it holds one. */
function expectedOf(host: unknown): ImportExpected | undefined {
  const e = (host as { import?: Partial<ImportExpected> } | null | undefined)?.import;
  return typeof e?.author === "string" && typeof e.branch === "string" && typeof e.via?.plugin === "string" && typeof e.via.command === "string" ? (e as ImportExpected) : undefined;
}

/** Whether `c` is the commit `want` describes, under `txId`. */
const isOurs = (c: CommittedTx, want: ImportExpected, txId: string): boolean =>
  c.tx.txId === txId && c.tx.author === want.author && c.tx.branch === want.branch && c.tx.via?.plugin === want.via.plugin && c.tx.via.command === want.via.command;

/** A record under the import's txId that is not its commit. */
const notOurs = (c: CommittedTx, want: ImportExpected): FinError =>
  finError("IDEM_KEY_REUSED", `txId ${c.tx.txId} names a commit this import did not make`, { txId: c.tx.txId, rev: c.rev, author: c.tx.author, requestedAuthor: want.author }, "Run the import again.");

/** The pause before waiting again for a job whose write started, when a wait for it failed. */
const ENDING_RETRY_MS = 100;

/**
 * What a run and its job's import handler share (module docs, step 3): `writing` once the
 * handler started the store call, `disarmed` once the run gave up on the job. Each is read and
 * set in one synchronous step, so exactly one of them wins.
 */
interface Arm {
  writing: boolean;
  disarmed: boolean;
}

/** Long enough for `engine.wait` to mean no deadline (a timer's longest delay); waited again on expiry. */
const NO_DEADLINE_MS = 2 ** 31 - 1;

/** A run waiting for its job's answer, by the hold its job names. */
interface Live {
  readonly owner: { readonly kind: string; readonly id: string };
  readonly name: string;
  readonly projectId: string;
  readonly branch: string;
  readonly pin: Pinned;
  readonly rights: JobRights;
  readonly expected: ImportExpected;
  readonly dryRun: boolean;
  readonly seenAt?: HostCommit["seen"];
  readonly commit: CommitAsInvoker;
  readonly arm: Arm;
  /** Whether the call was decided by the command rules: its commit is then the run's, authorized. */
  readonly decided: boolean;
}

const fileTimeout = (name: string, timeoutS: number): FinError =>
  finError("PLUGIN_TIMEOUT", `${name} did not finish within ${timeoutS} s`, { name, timeoutS }, "Run it again; if it keeps timing out, its plugin is too slow for this file.");

const lostHold = (): FinError => finError("JOB_PARAMS_INVALID", "params.snapshot: is no longer held (run the file command again)", { field: "snapshot" }, "file commands are started by the host; report it if it repeats");

export function makeFileRun(d: FileRunDeps) {
  const live = new Map<string, Live>();

  const pause = d.waitAgainAfter ?? (() => Effect.sleep(ENDING_RETRY_MS));

  /** `id` once it ended, when it did (a terminal view), else `undefined`. */
  const endedView = (id: string): Effect.Effect<JobView | undefined, never> =>
    Effect.map(Effect.exit(d.engine.get(id)), (x) => (Exit.isSuccess(x) && x.value.finishedAt !== undefined ? x.value : undefined));

  /**
   * A wait for `id` that fails for another reason than its deadline re-reads the job: one that
   * ended is the answer, else the wait's error.
   */
  const waitFor = (id: string, timeoutMs: number): Effect.Effect<ReadonlyArray<JobView>, FinError> =>
    d.engine.wait([id], { timeoutMs }).pipe(
      Effect.catchIf(
        (e) => e.code !== "WAIT_TIMEOUT",
        (e) => Effect.flatMap(endedView(id), (v) => (v === undefined ? Effect.fail(e) : Effect.succeed([v]))),
      ),
    );

  /** `id`'s end, with no bound: only for a job whose write started (finite). A failed wait is waited again after a pause. */
  const ending = (id: string): Effect.Effect<ReadonlyArray<JobView>, FinError> =>
    Effect.suspend(() =>
      waitFor(id, NO_DEADLINE_MS).pipe(
        // A wait that failed or died (the job store's read threw inside it) alike: the write is still finite.
        Effect.catch(() => Effect.andThen(pause(), ending(id))),
        Effect.catchDefect(() => Effect.andThen(pause(), ending(id))),
      ),
    );

  /** Fires `id`'s cancel without waiting for it (a worker that ignores it must not hold the run). */
  const fireCancel = (id: string): Effect.Effect<void> => Effect.sync(() => void Effect.runFork(Effect.ignore(d.engine.cancel(id))));

  /**
   * The run would answer `error` instead of the job's end: in one synchronous step, a started
   * write is waited for and its job's end answered; else the import is disarmed and `error`
   * answered (module docs, step 3).
   */
  const giveUp = (id: string, arm: Arm, error: Effect.Effect<never, FinError>): Effect.Effect<ReadonlyArray<JobView>, FinError> =>
    Effect.suspend(() => {
      if (arm.writing) return ending(id);
      arm.disarmed = true;
      return error;
    });

  const defaultCaller = (principal: Principal): DataCaller => ({ agent: actsForAgent(principal), ...(isAgentSession(principal) ? { session: principal.id } : {}) });

  /** A failed job's error as the caller receives it: M2-scrubbed (`errorForAgent`) for agent callers, `asError` for people. */
  const jobErrorFor = (principal: Principal, caller: DataCaller, projectId: string, err: NonNullable<JobView["error"]>): FinError => {
    if (!caller.agent) return asError(err, principalClass(principal) === "person");
    const scrub = dataScrubber(d.host.rootsOf?.(projectId) ?? hostRoots(), d.projects.dirOf?.(projectId));
    const e = errorForAgent(err, scrub);
    return new FinError({ code: e.code, message: e.message, details: e.details, ...(e.fix === undefined ? {} : { fix: e.fix }) });
  };

  /**
   * The job's answer: run once (module docs, step 3). Past the deadline the job's cancel is
   * fired and the run gives up (`giveUp`); a wait that failed for another reason answers a job
   * that ended, else gives up with that error. Any other way out (the caller gone) gives up too
   * before the release.
   */
  const runJob = (principal: Principal, caller: DataCaller, projectId: string, name: string, timeoutS: number, submit: Parameters<JobEngine["submit"]>[1], arm: Arm, spend?: () => void): Effect.Effect<unknown, FinError> =>
    Effect.acquireUseRelease(
      Effect.suspend(() => {
        // From here plugin code may run: the grant the call consumed is used up (`FileImportRequest.decided`).
        spend?.();
        return d.engine.submit({ kind: principal.kind as JobView["owner"]["kind"], id: principal.id }, submit);
      }),
      (job) =>
        Effect.gen(function* () {
          let late = false;
          const ended = yield* waitFor(job.id, timeoutS * 1000).pipe(
            Effect.catch((e: FinError) =>
              e.code === "WAIT_TIMEOUT"
                ? Effect.andThen(fireCancel(job.id), Effect.suspend(() => ((late = true), giveUp(job.id, arm, Effect.fail(fileTimeout(name, timeoutS))))))
                : giveUp(job.id, arm, Effect.fail(e)),
            ),
            // A wait that died gives up as one that failed (a started write is then waited for).
            Effect.catchDefect((defect) => giveUp(job.id, arm, Effect.fail(toFinError(defect)))),
          );
          const done = ended[0];
          if (done === undefined) return yield* Effect.fail(finError("INTERNAL", "the file command's job vanished", { job: job.id }));
          if (done.state === "succeeded") return done.result as unknown;
          // Cancelled at the deadline, whether the worker stopped or its import was refused.
          if (late && (done.state === "cancelled" || done.error?.code === "JOB_CANCELLED")) return yield* Effect.fail(fileTimeout(name, timeoutS));
          if (done.error !== undefined) return yield* Effect.fail(jobErrorFor(principal, caller, projectId, done.error));
          return yield* Effect.fail(finError("JOB_CANCELLED", `${name} was cancelled`, { name, job: job.id }));
        }),
      // The caller gone (or the run failed): a started write is waited for; else the import is
      // disarmed. Then the cancel is fired, and the release that follows lets the snapshot go.
      (job, exit) =>
        Exit.isSuccess(exit)
          ? Effect.void
          : Effect.suspend(() => {
              if (arm.writing) return Effect.ignore(ending(job.id));
              arm.disarmed = true;
              return Effect.void;
            }).pipe(Effect.andThen(fireCancel(job.id))),
    );

  /** An import of `r.command` as `principal` (module docs). */
  const runImport = (principal: Principal, r: FileImportRequest): Effect.Effect<PluginCommandRunResult, FinError> =>
    Effect.gen(function* () {
      const name = `plugin:${r.plugin.id}/${r.command.name}`;
      // The plugin the command rules decided on, resolved again here, before anything runs.
      const changed = drift(r.decided?.authorization, { plugin: r.plugin.id, version: r.plugin.version, grants: grantsDigest(r.plugin.grants), entry: r.command.name });
      if (changed !== undefined) return yield* Effect.fail(changed);
      const sessionRoot = d.sessionRootOf?.(principal);
      const invoker = { kind: principal.kind, id: principal.id, scopes: principal.scopes, projects: principal.projects };
      const rights = d.host.rightsOf(invoker, fileGrants("import", r.plugin.grants), sessionRoot);
      const denied = requirePermission(rights, "project:write");
      if (denied !== undefined) return yield* Effect.fail(denied);
      const input = yield* measureFileInput(r.source, r.command.accepts ?? []);
      r.onMeasured?.(input.bytes);
      const branchName = r.branch ?? "main";
      const branch = yield* d.projects.resolveBranch(r.projectId, branchName);
      // An agent's rights reach its session's subtree: another branch is refused before its
      // snapshot is read or a job runs, as `plugin.command.run` refuses it.
      if (rights.branch != null || isAgentSession(rights.principal)) {
        const reach = d.host.reach?.();
        if (reach === undefined) return yield* Effect.fail(finError("PLUGIN_RUNTIME_UNAVAILABLE", "this server does not run file commands", {}));
        yield* checkBranch(rights, r.projectId, branch, reach).pipe(Effect.catchIf((e) => e.code === "BRANCH_NOT_ALLOWED", () => Effect.fail(branchNotAllowed("plugin.file.run", branchName))));
      }
      const snap = yield* d.projects.snapshot(r.projectId, branch);
      const pin = d.host.rootsOf === undefined ? pinOf(snap) : pinOf(snap, d.host.rootsOf(r.projectId));
      const seenAt = d.seenOf?.(principal, r.projectId, branch);
      const via = { plugin: `${r.plugin.id}@${r.plugin.version}`, command: r.command.name };
      // Before the hold: nothing between taking it and the release's install may throw.
      const expected: ImportExpected = { author: yield* Effect.try({ try: () => d.authorOf(principal), catch: toFinError }), branch, via };
      const timeoutS = r.command.timeoutS ?? FILE_DEFAULT_TIMEOUT_S;
      const arm: Arm = { writing: false, disarmed: false };
      return yield* Effect.acquireUseRelease(
        Effect.sync(() => {
          const held = d.host.calls.hold(r.projectId, branch, pin);
          live.set(held.id, { owner: { kind: principal.kind, id: principal.id }, name, projectId: r.projectId, branch, pin, rights, expected, dryRun: r.dryRun === true, ...(seenAt === undefined ? {} : { seenAt }), commit: r.commit, arm, decided: r.decided?.authorization !== undefined });
          return held;
        }),
        (held) =>
          Effect.gen(function* () {
            const run: FileRun = { command: r.command.name, direction: "import", args: r.args as FileRun["args"], input, snapshot: { project: r.projectId, branch, rev: pin.rev, held: held.id } };
            const submit = fileSubmit(d.host, { owner: { kind: principal.kind as JobView["owner"]["kind"], id: principal.id }, invoker, ...(sessionRoot === undefined ? {} : { sessionRoot }), plugin: r.plugin, run, location: r.source, project: r.projectId });
            const egress = r.decided?.authorization;
            const host = { ...(submit.host as Record<string, unknown> | undefined), import: expected, ...(egress === undefined ? {} : { egress }) };
            const answer = yield* runJob(principal, r.caller ?? defaultCaller(principal), r.projectId, name, timeoutS, { ...submit, host, priority: "interactive" }, arm, r.decided?.spend);
            return answer as PluginCommandRunResult;
          }),
        (held) =>
          Effect.sync(() => {
            live.delete(held.id);
            held.release();
          }),
      );
    });

  /**
   * The import's own commit under `jobId`, as its answer: `undefined` when no record is there,
   * `IDEM_KEY_REUSED` when the record is not the import's (module docs).
   */
  const recorded = (project: string, jobId: string, want: ImportExpected, rev: number): Effect.Effect<PluginCommandRunResult | undefined, FinError> =>
    Effect.gen(function* () {
      const got = yield* d.projects.txGet(project, jobId);
      if (got === null || !("tx" in got)) return undefined;
      if (!isOurs(got, want, jobId)) return yield* Effect.fail(notOurs(got, want));
      return { outcome: got.rev === rev + 1 ? "accepted" : "rebased", txId: got.tx.txId, rev: got.rev } satisfies PluginCommandRunResult;
    });

  /** The answer of an import whose run is gone: only its own commit record, else a refusal (module docs). */
  const answered = (ctx: FileOutputCtx): Effect.Effect<PluginCommandRunResult, FinError> =>
    Effect.gen(function* () {
      const want = expectedOf(ctx.host);
      const project = ctx.job.project;
      const got = want === undefined || project === undefined ? undefined : yield* recorded(project, ctx.job.id, want, ctx.job.params.snapshot?.rev ?? 0);
      if (got === undefined) return yield* Effect.fail(lostHold());
      return got;
    });

  /** The kind's import handler (module docs, step 4). */
  const importDirection: FileDirectionHandler = (ctx) =>
    Effect.gen(function* () {
      if (ctx.result.direction !== "import") return yield* Effect.fail(finError("INTERNAL", "an import handler got another direction's answer", { direction: ctx.result.direction }));
      // A cancelled import never commits: one asked to cancel before its hooks (its worker
      // answered in the cancel's grace) is refused, whether or not its run still waits; a cancel
      // in the hooks asks nothing (module docs, step 3).
      if (d.engine.cancelRequested(ctx.job.id)) return yield* Effect.fail(finError("JOB_CANCELLED", `${ctx.job.params.command} was cancelled before it committed`, { name: ctx.job.params.command, job: ctx.job.id }));
      const held = ctx.job.params.snapshot?.held;
      const run = held === undefined ? undefined : live.get(held);
      const owner = ctx.job.owner;
      if (ctx.rerun || run === undefined || !samePrincipal(run.owner, owner) || run.projectId !== ctx.job.project) return yield* answered(ctx);
      // The transaction as the plugin sent it (its typed decoding drops unknown keys), checked
      // strictly as a command's.
      const sent = (ctx.sent as { tx?: unknown } | null)?.tx;
      if (sent === null || typeof sent !== "object" || Array.isArray(sent)) return yield* Effect.fail(finError("INTERNAL", "an import's answer has no transaction", {}));
      const { expected } = run;
      const checked = yield* checkOutcome(run.name, run.pin, { kind: "tx", ...sent }, { txId: ctx.job.id, author: expected.author, branch: run.branch, baseRev: run.pin.rev, via: expected.via });
      if (checked.kind !== "tx") return yield* Effect.fail(finError("INTERNAL", "an import's answer is not a transaction", {}));
      // The run gave up on it (its deadline, a failed wait, the caller gone): never written. Else
      // it is writing from here, and the run waits for it. One synchronous step (module docs, step 3).
      if (run.arm.disarmed) return yield* Effect.fail(finError("JOB_CANCELLED", `${run.name} was given up before it committed`, { name: run.name, job: ctx.job.id }));
      run.arm.writing = true;
      // In this hook, with no timer over it (module docs, step 3).
      // The run's own commit, host-only: its egress rule is the call's, already decided.
      const authorized: RunAuthorization | undefined = run.decided ? { job: ctx.job.id, principal: run.owner, plugin: expected.via.plugin, command: expected.via.command, projectId: run.projectId, branch: run.branch } : undefined;
      const out = yield* Effect.exit(commitTx(run.commit, { projectId: run.projectId, tx: checked.tx, pin: run.pin, rights: run.rights, via: expected.via, dryRun: run.dryRun, ...(run.seenAt === undefined ? {} : { seenAt: run.seenAt }), ...(authorized === undefined ? {} : { authorized }) }));
      // A failed call may still have written: only the import's own record answers it; a foreign
      // record, none, or a failed lookup keeps the refusal (module docs).
      if (Exit.isFailure(out)) {
        const own = run.dryRun ? undefined : yield* Effect.map(Effect.exit(recorded(run.projectId, ctx.job.id, expected, run.pin.rev)), (x) => (Exit.isSuccess(x) ? x.value : undefined));
        return own ?? (yield* Effect.failCause(out.cause));
      }
      // The store answers a txId already committed with that record (a commit's answer, or a
      // plan's `deduped`): only the import's own commit, or its own plan, is its answer.
      const rec = out.value.record;
      if (rec !== undefined && (!isOurs(rec, expected, ctx.job.id) || (run.dryRun && (rec as { deduped?: unknown }).deduped === true))) return yield* Effect.fail(notOurs(rec, expected));
      return out.value.result;
    });

  const exportUnserved = (): FinError => finError("PLUGIN_RUNTIME_UNAVAILABLE", "this server does not run file exports", { kind: "plugin.file", reason: "exportNotServed" });

  /** An export of `r.command` as `principal` (module docs, export half). */
  const runExport = (principal: Principal, r: FileExportRequest): Effect.Effect<FileExported, FinError> =>
    Effect.gen(function* () {
      const name = `plugin:${r.plugin.id}/${r.command.name}`;
      // The plugin the command rules decided on, resolved again here, before anything runs.
      const changed = drift(r.decided?.authorization, { plugin: r.plugin.id, version: r.plugin.version, grants: grantsDigest(r.plugin.grants), entry: r.command.name });
      if (changed !== undefined) return yield* Effect.fail(changed);
      const sessionRoot = d.sessionRootOf?.(principal);
      const invoker = { kind: principal.kind, id: principal.id, scopes: principal.scopes, projects: principal.projects };
      const rights = d.host.rightsOf(invoker, fileGrants("export", r.plugin.grants), sessionRoot);
      const denied = requirePermission(rights, "project:read");
      if (denied !== undefined) return yield* Effect.fail(denied);
      const serverData = d.serverData;
      if (serverData === undefined) return yield* Effect.fail(exportUnserved());
      const projectDir = d.projects.dirOf?.(r.projectId);
      if (projectDir === undefined) return yield* Effect.fail(finError("PROJECT_NOT_FOUND", `project ${r.projectId} is not open`, { projectId: r.projectId }));
      const out = yield* exportTarget({ principal, projectDir, pluginId: r.plugin.id, ...(r.out === undefined ? {} : { out: r.out }), ...(r.roots === undefined ? {} : { roots: r.roots }), protect: [serverData] });
      const branchName = r.branch ?? "main";
      const branch = yield* d.projects.resolveBranch(r.projectId, branchName);
      // An agent's rights reach its session's subtree, as for an import.
      if (rights.branch != null || isAgentSession(rights.principal)) {
        const reach = d.host.reach?.();
        if (reach === undefined) return yield* Effect.fail(finError("PLUGIN_RUNTIME_UNAVAILABLE", "this server does not run file commands", {}));
        yield* checkBranch(rights, r.projectId, branch, reach).pipe(Effect.catchIf((e) => e.code === "BRANCH_NOT_ALLOWED", () => Effect.fail(branchNotAllowed("plugin.file.run", branchName))));
      }
      const snap = yield* d.projects.snapshot(r.projectId, branch);
      const pin = d.host.rootsOf === undefined ? pinOf(snap) : pinOf(snap, d.host.rootsOf(r.projectId));
      return yield* Effect.acquireUseRelease(
        Effect.sync(() => d.host.calls.hold(r.projectId, branch, pin)),
        (held) =>
          Effect.gen(function* () {
            const run: FileRun = { command: r.command.name, direction: "export", args: r.args as FileRun["args"], snapshot: { project: r.projectId, branch, rev: pin.rev, held: held.id } };
            const owner = { kind: principal.kind as JobView["owner"]["kind"], id: principal.id };
            const submit = fileSubmit(d.host, { owner, invoker, ...(sessionRoot === undefined ? {} : { sessionRoot }), plugin: r.plugin, run, out, project: r.projectId });
            const arm: Arm = { writing: false, disarmed: false };
            const egress = r.decided?.authorization;
            const host = { ...(submit.host as Record<string, unknown> | undefined), ...(egress === undefined ? {} : { egress }) };
            return (yield* runJob(principal, r.caller ?? defaultCaller(principal), r.projectId, name, r.command.timeoutS ?? FILE_DEFAULT_TIMEOUT_S, { ...submit, host, priority: "interactive" }, arm, r.decided?.spend)) as FileExported;
          }),
        (held) => Effect.sync(() => held.release()),
      );
    });

  /** The kind's export handler: the outputs placed (`placeExport`). */
  const exportDirection: FileDirectionHandler = (ctx) =>
    d.serverData === undefined
      ? Effect.fail(exportUnserved())
      : placeExport({ serverData: d.serverData, ...(d.swept === undefined ? {} : { swept: d.swept }), ...(d.exportHooks === undefined ? {} : { hooks: d.exportHooks }), ...(d.log === undefined ? {} : { log: d.log }) }, ctx);

  return { runImport, runExport, directions: { import: importDirection, export: exportDirection } };
}

export type FileRunner = ReturnType<typeof makeFileRun>;

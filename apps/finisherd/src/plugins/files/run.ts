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
//    plugin's run: past it the run cancels the job and waits for its end with no deadline (a
//    cancel's grace and the hooks are finite), answering from it: the commit, or for a job
//    cancelled or refused as cancelled, `PLUGIN_TIMEOUT`. A cancelled import never commits: the
//    handler refuses (`JOB_CANCELLED`) an import whose job was asked to cancel before its hooks,
//    even when its worker answered in the cancel's grace; a cancel in the hooks asks nothing,
//    and the commit then ends the job. A wait that fails for another reason re-reads the job and
//    answers one that ended. Past the cancel it waits on with no bound only while the job may
//    still commit (in its hooks, or in its cancel's grace); a job that cannot (a cancel whose
//    write failed left it `queued`) gets a few short waits, then the error is answered and the
//    hold released. A cancel that fails is answered unless the job may still commit. The store
//    write runs inside the job's `onSucceeded` hook, which no timer bounds (`FILE_HOOK_TIMEOUT_S`),
//    so the job's end is always the write's outcome. The held snapshot and the run's entry go
//    only once the job ended (`runJob`'s release), so nothing runs untracked;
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
import { type FinError, isAgentSession, type JobView, type Principal, samePrincipal } from "@finisher/contracts";
import type { CommittedTx, FileCommandContribution, FileRun, JobRights, Permission, PluginCommandRunResult } from "@finisher/core-types";
import { Effect, Exit } from "effect";
import { branchNotAllowed } from "../../chain/fixes.ts";
import { finError, toFinError } from "../../errors.ts";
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
import { type FileSource, measureFileInput } from "./input.ts";

export interface FileRunDeps {
  readonly host: Pick<PluginHost, "rightsOf"> & {
    readonly calls: Pick<HostCalls, "hold">;
    /** The branch reach of the host's calls (`checkBranch`); unset until the host serves them. */
    reach?(): Pick<ReachDeps, "subtree"> | undefined;
    /** The known roots of a project's text (#697); the host's folders alone without it. */
    rootsOf?(projectId: string): readonly string[];
  };
  readonly engine: Pick<JobEngine, "submit" | "wait" | "get" | "cancel" | "cancelRequested" | "inHooks">;
  readonly projects: Pick<ProjectRegistryShape, "resolveBranch" | "snapshot" | "txGet">;
  /** The author the invoker's records carry (the chain stamps a credential's own anyway). */
  readonly authorOf: (p: Principal) => string;
  /** An agent session's reach (`sessionReach`). */
  readonly sessionRootOf?: (p: Principal) => SessionReach | undefined;
  /** An `agent` or `mcp` invoker's read cursor on a branch id, read at invoke. */
  readonly seenOf?: (p: Principal, projectId: string, branch: string) => HostCommit["seen"];
  /** The pause before the run waits again for a job whose wait failed (`ENDING_RETRY_MS` by default; tests inject theirs). */
  readonly waitAgainAfter?: () => Effect.Effect<void>;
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

/** The pause before waiting again for a job whose wait failed while it had not ended. */
const ENDING_RETRY_MS = 100;
/** How many short waits a job that cannot commit (not in its hooks, not in a cancel's grace) gets before the run answers. */
const ENDING_TRIES = 3;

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
}

const fileTimeout = (name: string, timeoutS: number): FinError =>
  finError("PLUGIN_TIMEOUT", `${name} did not finish within ${timeoutS} s`, { name, timeoutS }, "Run it again; if it keeps timing out, its plugin is too slow for this file.");

const lostHold = (): FinError => finError("JOB_PARAMS_INVALID", "params.snapshot: is no longer held (run the file command again)", { field: "snapshot" }, "file commands are started by the host; report it if it repeats");

export function makeFileRun(d: FileRunDeps) {
  const live = new Map<string, Live>();

  const pause = d.waitAgainAfter ?? (() => Effect.sleep(ENDING_RETRY_MS));
  /** Whether job `id` may still commit: in its hooks, or asked to cancel (its grace) and so still running. */
  const committing = (id: string): boolean => d.engine.inHooks(id) || d.engine.cancelRequested(id);

  /** `id` once it ended, when it did (a terminal view), else `undefined`. */
  const endedView = (id: string): Effect.Effect<JobView | undefined, never> =>
    Effect.map(Effect.exit(d.engine.get(id)), (x) => (Exit.isSuccess(x) && x.value.finishedAt !== undefined ? x.value : undefined));

  /**
   * A wait for `id` that fails for another reason than its deadline re-reads the job: one that
   * ended is the answer, else the wait's error (both of `runJob`'s waits).
   */
  const waitFor = (id: string, timeoutMs: number): Effect.Effect<ReadonlyArray<JobView>, FinError> =>
    d.engine.wait([id], { timeoutMs }).pipe(
      Effect.catchIf(
        (e) => e.code !== "WAIT_TIMEOUT",
        (e) => Effect.flatMap(endedView(id), (v) => (v === undefined ? Effect.fail(e) : Effect.succeed([v]))),
      ),
    );

  /**
   * `id`'s end. Unbounded only while the job may still commit (`committing`: in its hooks, or
   * asked to cancel and in its grace; both finite): a wait that fails then is waited again after
   * a pause, so one that keeps failing does not spin. A job that cannot commit (it cannot run its
   * hooks: a cancel whose write failed left it `queued`) gets `ENDING_TRIES` short waits, then
   * the last wait's error.
   */
  const ending = (id: string, tries = 0): Effect.Effect<ReadonlyArray<JobView>, FinError> =>
    Effect.suspend(() =>
      waitFor(id, committing(id) ? NO_DEADLINE_MS : ENDING_RETRY_MS).pipe(
        Effect.catch((e: FinError) => {
          if (committing(id)) return Effect.andThen(pause(), ending(id));
          if (tries + 1 >= ENDING_TRIES) return Effect.fail(e);
          return Effect.andThen(pause(), ending(id, tries + 1));
        }),
      ),
    );

  /**
   * The job's answer: run once (module docs, step 3). At the deadline the job is cancelled; one
   * already in its hooks (its commit) is waited for with no deadline. A wait that failed for
   * another reason answers the job when it ended. Any other way out cancels the job and waits
   * for its end, so the release that follows never leaves it running.
   */
  const runJob = (principal: Principal, name: string, timeoutS: number, submit: Parameters<JobEngine["submit"]>[1]): Effect.Effect<unknown, FinError> =>
    Effect.acquireUseRelease(
      d.engine.submit({ kind: principal.kind as JobView["owner"]["kind"], id: principal.id }, submit),
      (job) =>
        Effect.gen(function* () {
          let late = false;
          const ended = yield* waitFor(job.id, timeoutS * 1000).pipe(
            Effect.catchIf(
              (e) => e.code === "WAIT_TIMEOUT",
              () =>
                Effect.gen(function* () {
                  // Past the deadline the answer is the job's end: a worker still in its grace may
                  // answer, and its import is then refused. A cancel that failed is answered,
                  // unless the job may still commit (it is waited for then).
                  const cancelled = yield* Effect.exit(d.engine.cancel(job.id));
                  late = true;
                  if (Exit.isFailure(cancelled) && !committing(job.id)) return yield* Effect.failCause(cancelled.cause);
                  return yield* ending(job.id);
                }),
            ),
          );
          const done = ended[0];
          if (done === undefined) return yield* Effect.fail(finError("INTERNAL", "the file command's job vanished", { job: job.id }));
          if (done.state === "succeeded") return done.result as unknown;
          // Cancelled at the deadline, whether the worker stopped or its import was refused.
          if (late && (done.state === "cancelled" || done.error?.code === "JOB_CANCELLED")) return yield* Effect.fail(fileTimeout(name, timeoutS));
          if (done.error !== undefined) return yield* Effect.fail(asError(done.error, principalClass(principal) === "person"));
          return yield* Effect.fail(finError("JOB_CANCELLED", `${name} was cancelled`, { name, job: job.id }));
        }),
      (job, exit) => (Exit.isSuccess(exit) ? Effect.void : Effect.ignore(d.engine.cancel(job.id)).pipe(Effect.andThen(Effect.ignore(ending(job.id))))),
    );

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
      return yield* Effect.acquireUseRelease(
        Effect.sync(() => {
          const held = d.host.calls.hold(r.projectId, branch, pin);
          live.set(held.id, { owner: { kind: principal.kind, id: principal.id }, name, projectId: r.projectId, branch, pin, rights, expected, dryRun: r.dryRun === true, ...(seenAt === undefined ? {} : { seenAt }), commit: r.commit });
          return held;
        }),
        (held) =>
          Effect.gen(function* () {
            const run: FileRun = { command: r.command.name, direction: "import", args: r.args as FileRun["args"], input, snapshot: { project: r.projectId, branch, rev: pin.rev, held: held.id } };
            const submit = fileSubmit(d.host, { owner: { kind: principal.kind as JobView["owner"]["kind"], id: principal.id }, invoker, ...(sessionRoot === undefined ? {} : { sessionRoot }), plugin: r.plugin, run, location: r.source, project: r.projectId });
            const host = { ...(submit.host as Record<string, unknown> | undefined), import: expected };
            const answer = yield* runJob(principal, name, timeoutS, { ...submit, host, priority: "interactive" });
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
      // A cancelled import never commits: one asked to cancel before its hooks (the caller's
      // deadline, the caller gone) is refused here, before the store; a cancel in the hooks asks
      // nothing (module docs, step 3).
      if (d.engine.cancelRequested(ctx.job.id)) return yield* Effect.fail(finError("JOB_CANCELLED", `${run.name} was cancelled before it committed`, { name: run.name, job: ctx.job.id }));
      // In this hook, with no timer over it (module docs, step 3).
      const out = yield* Effect.exit(commitTx(run.commit, { projectId: run.projectId, tx: checked.tx, pin: run.pin, rights: run.rights, via: expected.via, dryRun: run.dryRun, ...(run.seenAt === undefined ? {} : { seenAt: run.seenAt }) }));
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

  return { runImport, directions: { import: importDirection } };
}

export type FileRunner = ReturnType<typeof makeFileRun>;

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
//    holding what its commit must be (`ImportExpected`: the author, the branch id, `via`); the
//    run waits for it until the command's own timeout (counted from the submit), and cancels it
//    on a failure or when the caller goes away. The store's write is uninterruptible and may
//    outlast both the run's deadline and the hook's own bound (`JOB_TIMEOUT`, which the plugin
//    family answers as `PLUGIN_TIMEOUT`): the handler starts it detached from the hook and
//    registers it on the run (`WriteState`). Once the job ended or the deadline passed, the run
//    closes that state (no write starts after it) and, when a write was started, awaits it with
//    no deadline (it is finite) and answers what it did; only a run with no write is a plain
//    `PLUGIN_TIMEOUT`, so a timeout never invites a second run while this one's commit may land;
// 4. the kind's import handler (`directions.import`, after the process exited) commits the
//    answer's `Import.tx` exactly as a command's `CommandOut::Tx` (`commit-tx.ts`): read from the
//    answer as the plugin sent it (`FileOutputCtx.sent`), so an op key fin-core does not know is
//    refused as for a command, checked by fin-core against the held snapshot
//    (`PLUGIN_TX_INVALID`), committed through the chain's `tx.commit` as the live invoker,
//    rebased by fin-core, an empty transaction a no-op, a dry run planned only. The handler finds
//    its run by the hold the job's `FileRun.snapshot.held` names (known before the submit, so a
//    job that ends at once still finds it); the job's answer is the run's.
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
  readonly engine: Pick<JobEngine, "submit" | "wait" | "cancel">;
  readonly projects: Pick<ProjectRegistryShape, "resolveBranch" | "snapshot" | "txGet">;
  /** The author the invoker's records carry (the chain stamps a credential's own anyway). */
  readonly authorOf: (p: Principal) => string;
  /** An agent session's reach (`sessionReach`). */
  readonly sessionRootOf?: (p: Principal) => SessionReach | undefined;
  /** An `agent` or `mcp` invoker's read cursor on a branch id, read at invoke. */
  readonly seenOf?: (p: Principal, projectId: string, branch: string) => HostCommit["seen"];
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

/**
 * A run's store write: started by the import handler, detached from its hook, so the run can
 * await it whatever ends the hook; `closed` once the run stopped waiting for one to start.
 */
interface WriteState {
  write?: Promise<Exit.Exit<PluginCommandRunResult, FinError>>;
  closed: boolean;
}

/** What a started write did: its answer or its refusal. */
const answerOf = (write: Promise<Exit.Exit<PluginCommandRunResult, FinError>>): Effect.Effect<PluginCommandRunResult, FinError> =>
  Effect.flatMap(Effect.promise(() => write), (x) => (Exit.isSuccess(x) ? Effect.succeed(x.value) : Effect.failCause(x.cause)));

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
  readonly timeoutS: number;
  readonly state: WriteState;
}

const fileTimeout = (name: string, timeoutS: number): FinError =>
  finError("PLUGIN_TIMEOUT", `${name} did not finish within ${timeoutS} s`, { name, timeoutS }, "Run it again; if it keeps timing out, its plugin is too slow for this file.");

const lostHold = (): FinError => finError("JOB_PARAMS_INVALID", "params.snapshot: is no longer held (run the file command again)", { field: "snapshot" }, "file commands are started by the host; report it if it repeats");

export function makeFileRun(d: FileRunDeps) {
  const live = new Map<string, Live>();

  /**
   * The job's answer: run once, cancelled unless it ended (a failure, the caller gone). With a
   * `state`, a write it started is the answer (module docs, step 3).
   */
  const runJob = (principal: Principal, name: string, timeoutS: number, submit: Parameters<JobEngine["submit"]>[1], state?: WriteState): Effect.Effect<unknown, FinError> =>
    Effect.acquireUseRelease(
      d.engine.submit({ kind: principal.kind as JobView["owner"]["kind"], id: principal.id }, submit),
      (job) =>
        Effect.gen(function* () {
          const ended = yield* d.engine.wait([job.id], { timeoutMs: timeoutS * 1000 }).pipe(
            Effect.map((v): ReadonlyArray<JobView> | undefined => v),
            Effect.catchIf((e) => e.code === "WAIT_TIMEOUT", () => Effect.succeed(undefined)),
          );
          if (state !== undefined) {
            state.closed = true;
            if (state.write !== undefined) return yield* answerOf(state.write);
          }
          if (ended === undefined) return yield* Effect.fail(fileTimeout(name, timeoutS));
          const done = ended[0];
          if (done === undefined) return yield* Effect.fail(finError("INTERNAL", "the file command's job vanished", { job: job.id }));
          if (done.state === "succeeded") return done.result as unknown;
          if (done.error !== undefined) return yield* Effect.fail(asError(done.error, principalClass(principal) === "person"));
          return yield* Effect.fail(finError("JOB_CANCELLED", `${name} was cancelled`, { name, job: job.id }));
        }),
      (job, exit) => (Exit.isSuccess(exit) ? Effect.void : Effect.ignore(d.engine.cancel(job.id))),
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
      const state: WriteState = { closed: false };
      return yield* Effect.acquireUseRelease(
        Effect.sync(() => {
          const held = d.host.calls.hold(r.projectId, branch, pin);
          live.set(held.id, { owner: { kind: principal.kind, id: principal.id }, name, projectId: r.projectId, branch, pin, rights, expected, dryRun: r.dryRun === true, ...(seenAt === undefined ? {} : { seenAt }), commit: r.commit, timeoutS, state });
          return held;
        }),
        (held) =>
          Effect.gen(function* () {
            const run: FileRun = { command: r.command.name, direction: "import", args: r.args as FileRun["args"], input, snapshot: { project: r.projectId, branch, rev: pin.rev, held: held.id } };
            const submit = fileSubmit(d.host, { owner: { kind: principal.kind as JobView["owner"]["kind"], id: principal.id }, invoker, ...(sessionRoot === undefined ? {} : { sessionRoot }), plugin: r.plugin, run, location: r.source, project: r.projectId });
            const host = { ...(submit.host as Record<string, unknown> | undefined), import: expected };
            const answer = yield* runJob(principal, name, timeoutS, { ...submit, host, priority: "interactive" }, state);
            return answer as PluginCommandRunResult;
          }),
        (held) =>
          Effect.sync(() => {
            live.delete(held.id);
            held.release();
          }),
      );
    });

  /** The answer of an import whose run is gone: only its own commit record, else a refusal (module docs). */
  const answered = (ctx: FileOutputCtx): Effect.Effect<PluginCommandRunResult, FinError> =>
    Effect.gen(function* () {
      const want = expectedOf(ctx.host);
      const project = ctx.job.project;
      const got = want === undefined || project === undefined ? null : yield* d.projects.txGet(project, ctx.job.id);
      if (want === undefined || got === null || !("tx" in got)) return yield* Effect.fail(lostHold());
      if (!isOurs(got, want, ctx.job.id)) return yield* Effect.fail(notOurs(got, want));
      const rev = ctx.job.params.snapshot?.rev ?? 0;
      return { outcome: got.rev === rev + 1 ? "accepted" : "rebased", txId: got.tx.txId, rev: got.rev } satisfies PluginCommandRunResult;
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
      const { expected, state } = run;
      const checked = yield* checkOutcome(run.name, run.pin, { kind: "tx", ...sent }, { txId: ctx.job.id, author: expected.author, branch: run.branch, baseRev: run.pin.rev, via: expected.via });
      if (checked.kind !== "tx") return yield* Effect.fail(finError("INTERNAL", "an import's answer is not a transaction", {}));
      const commit = Effect.gen(function* () {
        const committed = yield* commitTx(run.commit, { projectId: run.projectId, tx: checked.tx, pin: run.pin, rights: run.rights, via: expected.via, dryRun: run.dryRun, ...(run.seenAt === undefined ? {} : { seenAt: run.seenAt }) });
        // The store answers a txId already committed with that record (a commit's answer, or a
        // plan's `deduped`): only the import's own commit, or its own plan, is its answer.
        const rec = committed.record;
        if (rec !== undefined && (!isOurs(rec, expected, ctx.job.id) || (run.dryRun && (rec as { deduped?: unknown }).deduped === true))) return yield* Effect.fail(notOurs(rec, expected));
        return committed.result;
      });
      // The run stopped waiting for a write: none starts now (no `yield` between this check and
      // the write's start). Started, the write runs detached from this hook, which its bound or
      // the job's end may stop; the run awaits it (module docs, step 3).
      if (state.closed) return yield* Effect.fail(fileTimeout(run.name, run.timeoutS));
      const write = Effect.runPromiseExit(commit);
      state.write = write;
      return yield* answerOf(write);
    });

  return { runImport, directions: { import: importDirection } };
}

export type FileRunner = ReturnType<typeof makeFileRun>;

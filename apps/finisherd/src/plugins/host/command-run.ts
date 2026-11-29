// `plugin.command.run` (sp8b plan Task 9; spec §3.8, Decision 7). In order:
// 1. the name resolves to an enabled plugin's command the caller may use (`PLUGIN_NOT_FOUND`),
//    and `args` pass the command's schema (`PLUGIN_COMMAND_ARGS {problems}`) before any job;
// 2. the branch resolves to its id and its snapshot is read **now** and held for the run
//    (`HostCalls.hold`): its rev is `CommandRun.rev`, every page the plugin reads, and the
//    transaction's `baseRev`, and its history generation goes with the commit, so a rewind in
//    between is `HISTORY_REWOUND` and a commit in between is rebased by fin-core from the rev
//    the plugin actually saw (never applied twice);
// 3. a `plugin.command` job owned by the invoker, `via` the plugin, with invoker ∩ grants as its
//    rights, runs on the key's warm process; the run is cancelled at the command's own
//    timeout (`PLUGIN_TIMEOUT`; counted from the submit, so time queued for a process counts)
//    or when the caller goes away;
// 4. `CommandOut::Data` is answered as is to a person and scrubbed for an agent caller, spilled
//    to its session's workspace when large (`command-data.ts`, 8J Task 3); `CommandOut::Tx` (only from a command whose manifest
//    says `writes`, and only with the `project:write` grant) is built as `Tx {baseRev, via,
//    author: the invoker}`, checked by fin-core against the held snapshot
//    (`PLUGIN_TX_INVALID {problems}`), then committed through the chain's `tx.commit` as the
//    live invoker (`commit`, wired in `handlers.ts`): its scopes, branch limits, write guard
//    and author apply as to any commit of the invoker's. `dryRun` takes the same path and the
//    store plans it (judged as the commit would be), committing nothing. fin-core's `CONFLICT`
//    is the outcome `conflict`, with its details (`seen`, `conflicts` naming each `since`
//    record; arch D41, #634). A transaction with no
//    ops is a no-op (owner decision, spec 8 §24.4): it passes `tx.commit`'s every check as a
//    commit would (refused or asked alike) and is never written (`HostCommit.empty`; the
//    store's `INVALID_OP {field: ops}` stays every other caller's rule), answering like a dry
//    run, `{outcome: data, rev, ops: []}`: the revision the plugin saw, no `txId`.
// 5. every outcome and refusal reaches `onRun` (the journal's `plugin.command`, Task 15).
// 6. the plugin is the one the command rules decided on (8J Task 4 review, `egress-authorization.ts`):
//    another id, version, grants or command than the decided ones is `CONFLICT {reason:
//    pluginChanged}` before any job; the job carries the decision (`host.egress`), and the run's
//    own commit a host-only `RunAuthorization`, so its egress rule is not asked a second time. Once
//    the job is submitted, plugin code may run: a later failure no longer gives back the one-time
//    grant the run consumed (`spend`).
// A name that is a live alias of the command (#727) runs it as its current name (the job, the
// transaction's `via` and the journal name the command), and the answer carries the host's
// `deprecated: {command, use}` notice; a retired alias is `COMMAND_RETIRED` at step 1.
// The invoker's read cursor (arch D41, #303) is read once, beside the snapshot pin (`seenOf`),
// and travels with the commit in the host's options (`HostCommit.seen`): the chain stamps the
// commit's `seenRev` from it. An `agent` or `mcp` invoker's `req.seenRev` and `seenGeneration` are
// ignored; any other invoker's `seenRev` goes into the transaction as sent, judged at the
// payload's `seenGeneration`, the generation it was read at (#690), else at the pinned
// snapshot's (`HostCommit.seenGeneration`), so a rewind between the reader's read and the pin
// is the store's `HISTORY_REWOUND`, never a judgment over history it did not read.
import { actsForAgent, type ErrorDetails, FinError, isAgentSession, type JobView, type Principal } from "@finisher/contracts";
import type { CommandRun, CommittedTx, PluginCommandRunRequest, PluginCommandRunResult } from "@finisher/core-types";
import { pluginCommandOutcome } from "@finisher/fin-node";
import { Effect, Exit } from "effect";
import { branchNotAllowed, branchNotReadable } from "../../chain/fixes.ts";
import { ulid } from "../../control/ulid.ts";
import { finError } from "../../errors.ts";
import type { JobEngine } from "../../jobs/api.ts";
import { COMMAND_KIND } from "../../jobs/kinds/plugin.command.ts";
import { type HostCalls, pinOf } from "./calls.ts";
import type { Generation } from "../../agent/read-cursors.ts";
import type { HostCommit } from "./commit-channel.ts";
import { type CommandEntry, type CommandRegistry, parseCommandName } from "./commands.ts";
import { principalClass } from "./keys.ts";
import { type CommandDataDeps, type DataCaller, dataCtx, forCaller } from "./command-data.ts";
import { scrubLogText } from "./log.ts";
import { checkBranch, type ReachDeps } from "./reach.ts";
import { type Invoker, requirePermission, type SessionReach } from "./rights.ts";
import type { JobRights, Permission } from "@finisher/core-types";
import { type CallDecision, drift, egressHost, grantsDigest, type RunAuthorization } from "../../agent/egress-authorization.ts";

/**
 * What a run did, for the journal (Task 15): never its data or the ops themselves. A name that
 * does not resolve (`PLUGIN_NOT_FOUND`, a disabled plugin) is reported with the plugin id and
 * command it names (no version), when it has that shape.
 */
export interface CommandRunEvent {
  /** `<id>@<version>`, or the bare id the name gave when it did not resolve. */
  readonly plugin: string;
  readonly command: string;
  readonly principal: { readonly kind: string; readonly id: string };
  /** The outcome, or the refusal's code. */
  readonly outcome: PluginCommandRunResult["outcome"] | "error";
  readonly code?: string;
  readonly dryRun: boolean;
  readonly ms: number;
  /** The arguments as validated (absent when they did not pass). */
  readonly args?: unknown;
  /** The committed transaction's id. */
  readonly txId?: string;
  /** Op kind → count of the ops the plugin returned (a commit, a conflict or a dry run). */
  readonly ops?: Readonly<Record<string, number>>;
}

/** Op kind (`op`, fin-core's wire name) → count. */
export function opCounts(ops: ReadonlyArray<unknown>): Record<string, number> {
  const counts: Record<string, number> = {};
  for (const o of ops) {
    const k = (o as { op?: unknown } | null)?.op;
    if (typeof k === "string") counts[k] = (counts[k] ?? 0) + 1;
  }
  return counts;
}

/** A commit through the chain as the live invoker (`handlers.ts`); a dry run commits nothing. */
export type CommitAsInvoker = (projectId: string, tx: unknown, generation: unknown, opts: { readonly via: { readonly plugin: string; readonly command: string }; readonly dryRun: boolean; readonly empty?: boolean; readonly seen?: NonNullable<HostCommit["seen"]>; readonly authorized?: RunAuthorization }) => Effect.Effect<CommittedTx | { readonly dryRun: true }, FinError>;

/** What the chain decided for a run (module docs, step 6). */
export type RunDecision = CallDecision;

export interface CommandRunDeps {
  readonly registry: CommandRegistry;
  readonly host: {
    rightsOf(invoker: Invoker, grants: ReadonlyArray<Permission>, sessionRoot?: SessionReach): JobRights;
    readonly calls: Pick<HostCalls, "hold">;
    /** The branch reach of the host's calls (`checkBranch`); unset until the host serves them. */
    reach?(): Pick<ReachDeps, "subtree"> | undefined;
    /** The known roots of a project's text (#697); the host's folders alone without it. */
    rootsOf?(projectId: string): readonly string[];
  };
  readonly engine: Pick<JobEngine, "submit" | "wait" | "cancel">;
  readonly projects: {
    resolveBranch(projectId: string, branch: string): Effect.Effect<string, FinError>;
    snapshot(projectId: string, branch: string): Effect.Effect<{ readonly rev: number; readonly project: unknown; readonly generation?: unknown }, FinError>;
  };
  readonly commit: CommitAsInvoker;
  /** An agent session's reach (`sessionReach`): its rights' branch reach. */
  readonly sessionRootOf?: (p: Principal) => SessionReach | undefined;
  /** The author the invoker's records carry (the chain stamps a credential's own anyway). */
  readonly authorOf: (p: Principal) => string;
  /** An `agent` or `mcp` invoker's read cursor on a branch id, read at invoke; `undefined` for any other invoker. */
  readonly seenOf?: (p: Principal, projectId: string, branch: string) => HostCommit["seen"];
  readonly onRun?: (e: CommandRunEvent) => void;
  readonly clock?: () => number;
  /** What an agent caller's `data` is scrubbed with and spilled to (`command-data.ts`). */
  readonly data?: CommandDataDeps;
}

export function commandTimeout(entry: CommandEntry): FinError {
  return finError(
    "PLUGIN_TIMEOUT",
    `${entry.info.name} did not finish within ${entry.info.timeoutS} s`,
    { name: entry.info.name, timeoutS: entry.info.timeoutS },
    "Run it again; if it keeps timing out, its plugin is too slow for this project.",
  );
}

function txInvalid(name: string, problems: NonNullable<ErrorDetails["PLUGIN_TX_INVALID"]["problems"]>): FinError {
  return finError("PLUGIN_TX_INVALID", `the transaction ${name} returned is not valid`, { name, problems }, "The plugin proposed a change Finisher refuses: report it to the plugin's publisher.");
}

const readOnly = (name: string): FinError =>
  txInvalid(name, [{ code: "PLUGIN_TX_INVALID", message: "the command's manifest does not say it writes", details: { reason: "readOnlyCommand" } }]);

/**
 * The job's error as the caller's. The SDKs carry a plugin error's `fix` in `details.fix` (the
 * envelope's `JobError` has no `fix`); for a person it becomes `FinError.fix`, scrubbed like the
 * plugin's log text (`plugin-errors.ts` already scrubbed it). An agent or MCP caller never gets
 * a plugin's fix: it would follow it as the host's next action. Only the codes a plugin may
 * answer with keep details at all (`pluginAnswerError`), each marked `source: "plugin"`.
 */
const asError = (e: { code: string; message: string; details?: unknown; fix?: string }, person: boolean): FinError => {
  const details = e.details !== null && typeof e.details === "object" ? { ...(e.details as Record<string, unknown>) } : {};
  const given = details["fix"];
  delete details["fix"];
  const lifted = person && typeof given === "string" && given.trim() !== "" ? scrubLogText(given) : undefined;
  const fix = e.fix ?? lifted;
  return new FinError({ code: e.code, message: e.message, details, ...(fix === undefined ? {} : { fix }) });
};

export function makeCommandRun(d: CommandRunDeps) {
  const clock = d.clock ?? Date.now;

  /**
   * Runs the job and answers its result (`CommandOut` as the plugin sent it). The job is
   * cancelled unless it ended: at the command's timeout (`PLUGIN_TIMEOUT`), on any failure of
   * the wait, and when the caller goes away (an interrupt, even right after the submit).
   */
  const runJob = (principal: Principal, entry: CommandEntry, params: CommandRun, rights: JobRights, decided: RunDecision): Effect.Effect<{ readonly job: string; readonly out: unknown }, FinError> =>
    Effect.acquireUseRelease(
      Effect.suspend(() => {
        // From here plugin code may run: the grant the run consumed is used up (step 6).
        decided.spend?.();
        return d.engine.submit(
          { kind: principal.kind as JobView["owner"]["kind"], id: principal.id },
          { kind: COMMAND_KIND, params, project: params.project, via: { plugin: entry.info.plugin }, rights, priority: "interactive", maxAttempts: 1, ...egressHost(decided.authorization) },
        );
      }),
      (job) =>
        Effect.gen(function* () {
          const ended = yield* d.engine
            .wait([job.id], { timeoutMs: entry.info.timeoutS * 1000 })
            .pipe(Effect.catchIf((e) => e.code === "WAIT_TIMEOUT", () => Effect.fail(commandTimeout(entry))));
          const done = ended[0];
          if (done === undefined) return yield* Effect.fail(finError("INTERNAL", "the command's job vanished", { job: job.id }));
          if (done.state === "succeeded") return { job: job.id, out: done.result as unknown };
          if (done.error !== undefined) return yield* Effect.fail(asError(done.error, principalClass(principal) === "person"));
          return yield* Effect.fail(finError("JOB_CANCELLED", `${entry.info.name} was cancelled`, { name: entry.info.name, job: job.id }));
        }),
      (job, exit) => (Exit.isSuccess(exit) ? Effect.void : Effect.ignore(d.engine.cancel(job.id))),
    );

  /** `caller`: who asks (`callerOf`); without it, an `agent` or `mcp` principal is an agent caller. */
  const run = (principal: Principal, req: PluginCommandRunRequest, caller: DataCaller = { agent: actsForAgent(principal), ...(isAgentSession(principal) ? { session: principal.id } : {}) }, decided: RunDecision = {}): Effect.Effect<PluginCommandRunResult, FinError> => {
    const started = clock();
    const dryRun = req.dryRun === true;
    let entry: CommandEntry | undefined;
    // What the journal gets beyond the outcome (set as the run gets there).
    let seen: { args?: unknown; txId?: string; ops?: Record<string, number> } = {};
    const body = Effect.gen(function* () {
      const e = yield* d.registry.resolve(principal, req.name);
      entry = e;
      const args = req.args ?? {};
      const checked = e.args.validate(args);
      if (!checked.ok) return yield* Effect.fail(finError("PLUGIN_COMMAND_ARGS", `the arguments of ${e.info.name} do not match its schema`, { name: e.info.name, problems: checked.problems }, "Check the command's arguments with `fin help`."));
      seen = { args };
      // The plugin decided on, resolved again here (step 6).
      const changed = drift(decided.authorization, { plugin: e.row.id, version: e.row.version, grants: grantsDigest(e.grants), entry: e.info.command });
      if (changed !== undefined) return yield* Effect.fail(changed);
      const sessionRoot = d.sessionRootOf?.(principal);
      const rights = d.host.rightsOf({ kind: principal.kind, id: principal.id, scopes: principal.scopes, projects: principal.projects }, e.grants, sessionRoot);
      // A writing command that could never commit is refused before it runs.
      if (e.info.writes) {
        const denied = requirePermission(rights, "project:write");
        if (denied !== undefined) return yield* Effect.fail(denied);
      }
      const branch = yield* d.projects.resolveBranch(req.projectId, req.branch ?? "main");
      // An agent's rights reach its session's subtree (a plan session's base alone, `subtree:
      // false`, #21): another branch is refused before its snapshot is read, a job runs or the
      // plugin learns its head (#532), by the check the plugin's own host reads make.
      if (rights.branch != null || isAgentSession(rights.principal)) {
        const reach = d.host.reach?.();
        if (reach === undefined) return yield* Effect.fail(finError("PLUGIN_RUNTIME_UNAVAILABLE", "this server does not run plugin commands", {}));
        yield* checkBranch(rights, req.projectId, branch, reach).pipe(
          Effect.catchIf((e) => e.code === "BRANCH_NOT_ALLOWED", () => Effect.fail((e.info.writes ? branchNotAllowed : branchNotReadable)("plugin.command.run", req.branch ?? "main"))),
        );
      }
      const snap = yield* d.projects.snapshot(req.projectId, branch);
      const pin = d.host.rootsOf === undefined ? pinOf(snap) : pinOf(snap, d.host.rootsOf(req.projectId));
      const seenAt = d.seenOf?.(principal, req.projectId, branch);
      return yield* Effect.acquireUseRelease(
        Effect.sync(() => d.host.calls.hold(req.projectId, branch, pin)),
        (held) => Effect.gen(function* () {
          const params: CommandRun = { command: e.info.command, args, project: req.projectId, branch, rev: pin.rev, snapshot: held.id };
          const { job, out } = yield* runJob(principal, e, params, rights, decided);
          // A read-only command's transaction is refused before fin-core applies anything.
          if (!e.info.writes && (out as { kind?: unknown } | null)?.kind === "tx") return yield* Effect.fail(readOnly(e.info.name));
          const via = { plugin: e.info.plugin, command: e.info.command };
          const checkedOut = pluginCommandOutcome(pin.json, out, { txId: ulid(clock()), author: d.authorOf(principal), branch, baseRev: pin.rev, via }, pin.seen);
          if (!checkedOut.ok) {
            if ("protocol" in checkedOut) return yield* Effect.fail(finError("PLUGIN_PROTOCOL", `${e.info.name} returned something that is not a command result: ${checkedOut.protocol}`, { name: e.info.name, error: checkedOut.protocol }));
            return yield* Effect.fail(txInvalid(e.info.name, [checkedOut.invalid]));
          }
          if (checkedOut.kind === "data") {
            const shown = yield* forCaller(caller.agent, checkedOut.value, dataCtx(d.data ?? {}, caller, req.projectId, `${e.info.command}-${job}`));
            const answer: PluginCommandRunResult = "data" in shown ? { outcome: "data", data: shown.data as PluginCommandRunResult["data"] & {} } : "spilled" in shown ? { outcome: "data", spilled: shown.spilled } : { outcome: "data", truncated: true, bytes: shown.bytes };
            return answer;
          }
          const denied = requirePermission(rights, "project:write");
          if (denied !== undefined) return yield* Effect.fail(denied);
          const ops = checkedOut.tx.ops;
          seen = { ...seen, ops: opCounts(ops) };
          // Nothing to commit: checked as the commit it would be, never written (no record, event
          // or audit row of one).
          const empty = ops.length === 0;
          // A person's `seenRev` is the transaction's own, read at the payload's generation (else
          // the pin's); a kept invoker's is stamped by the chain.
          const own = seenAt === undefined && req.seenRev != null;
          const sent = own ? { ...checkedOut.tx, seenRev: req.seenRev } : checkedOut.tx;
          const readAt = (req.seenGeneration ?? pin.generation) as Generation | undefined;
          const seenOpts = seenAt !== undefined ? { seen: seenAt } : own && readAt !== undefined ? { seenGeneration: readAt } : {};
          // The run's own commit, host-only (step 6): its egress rule is the run's, already decided.
          const authorized: RunAuthorization | undefined = decided.authorization === undefined ? undefined : { job, principal: { kind: principal.kind, id: principal.id }, plugin: via.plugin, command: via.command, projectId: req.projectId, branch };
          const committed = yield* d.commit(req.projectId, sent, pin.generation, { via, dryRun, ...(empty ? { empty } : {}), ...seenOpts, ...(authorized === undefined ? {} : { authorized }) }).pipe(
            Effect.map((c) => ({ c }) as const),
            // Only a CONFLICT is an outcome; HISTORY_REWOUND (a cursor of a rewound line) stays the RPC's error (#634).
            Effect.catchIf(
              (x) => x.code === "CONFLICT",
              (x) => Effect.succeed({ conflict: x } as const),
            ),
          );
          if ("conflict" in committed) {
            const details = committed.conflict.details;
            return { outcome: "conflict", rev: pin.rev, ops, ...(details === undefined || details === null ? {} : { details }) } satisfies PluginCommandRunResult;
          }
          const c = committed.c;
          // A dry run's plan (or an empty transaction's `{dryRun: true}`): nothing was committed.
          if (dryRun || "dryRun" in c) return { outcome: "data", ...(dryRun ? { dryRun: true } : {}), rev: pin.rev, ops } satisfies PluginCommandRunResult;
          seen = { ...seen, txId: c.tx.txId };
          return { outcome: c.rev === pin.rev + 1 ? "accepted" : "rebased", txId: c.tx.txId, rev: c.rev } satisfies PluginCommandRunResult;
        }),
        (held) => Effect.sync(held.release),
      );
    });
    const report = (outcome: CommandRunEvent["outcome"], code?: string) =>
      Effect.sync(() => {
        if (d.onRun === undefined) return;
        // A refusal before the name resolved names what the caller asked for (no version).
        const named = entry === undefined ? parseCommandName(req.name) : { id: entry.info.plugin, command: entry.info.command };
        if (named === undefined) return;
        d.onRun({ plugin: named.id, command: named.command, principal: { kind: principal.kind, id: principal.id }, outcome, ...(code === undefined ? {} : { code }), dryRun, ms: clock() - started, ...seen });
      });
    return body.pipe(
      // The host's notice, never the plugin's: a call by a live alias (#727).
      Effect.map((r): PluginCommandRunResult => (entry?.called === undefined ? r : { ...r, deprecated: { command: entry.called, use: entry.info.name } })),
      Effect.tap((r) => report(r.outcome)),
      Effect.tapError((e) => report("error", e.code)),
    );
  };

  return { run };
}

export type CommandRunner = ReturnType<typeof makeCommandRun>;

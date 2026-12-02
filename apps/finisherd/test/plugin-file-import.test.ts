// A file import's commit (8L Task 5, Decision 5): `Import.tx` takes a command's path
// (`commit-tx.ts`). The branch snapshot is held at submit and the transaction is checked by
// fin-core against it (`PLUGIN_TX_INVALID`), then committed through the chain's own `tx.commit`
// as the live invoker, rebased by fin-core over what landed since; an empty transaction is a
// no-op, a dry run plans only, and an import without the `project:write` grant never runs. The
// import's txId is its job's id, so a restart's re-run of the kind's `onSucceeded` finds the
// earlier commit and answers it, never committing again. The fixture plugin (the 8B probe) is
// installed straight into the control tables through the cold rig (`fileCommands` is not
// consumable until Task 7), under the real plugin host, job engine, project registry and chain.
// Every wait is on a gate the test opens or a state it polls, never on the clock.
import { mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { defaultScopes, type FinError, type JobView, type Principal } from "@finisher/contracts";
import type { CommittedTx, FileRun, Permission, PluginCommandRunResult } from "@finisher/core-types";
import { type Clock, Effect, Exit, Fiber, Layer, Scope } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import { withChain } from "../src/chain/chain.ts";
import { withoutVia } from "../src/chain/client-via.ts";
import { chainOf, writeGuardOf } from "../src/chain/chain.ts";
import { authorOf } from "../src/chain/policy.ts";
import { Connections } from "../src/connections.ts";
import { actorFor } from "../src/diagnostics.ts";
import { finError } from "../src/errors.ts";
import type { Engine } from "../src/jobs/engine.ts";
import type { KindSpec } from "../src/jobs/kinds.ts";
import { FILE_KIND, type FileOutputCtx, fileKind } from "../src/jobs/kinds/plugin.file.ts";
import { makeFileRun } from "../src/plugins/files/run.ts";
import { type HostCommit, hostCommitOf, txToCommit, withHostCommit } from "../src/plugins/host/commit-channel.ts";
import type { CommitAsInvoker } from "../src/plugins/host/commit-tx.ts";
import type { RunDecision } from "../src/plugins/host/command-run.ts";
import { grantsDigest } from "../src/agent/egress-authorization.ts";
import { LOCAL } from "../src/principal.ts";
import { makeProjectRegistry, type ProjectRegistryShape } from "../src/projects.ts";
import { testClock } from "./support/jobs.ts";
import { addAsset, insert, tx } from "./support/ndjson-client.ts";
import { closeColdRigs, type ColdRig, coldRig, ID, probeDir, VERSION } from "./support/plugin-cold-rig.ts";

const LONG = 60_000;
const SRT = "1\n00:00:00,000 --> 00:00:01,000\nhello\n";
const ARGS = { type: "object", additionalProperties: true, properties: {} };
const IMPORT = { name: "srt", title: "Import SRT", direction: "import", accepts: ["application/x-subrip"], args: ARGS };
const PLUGIN = `${ID}@${VERSION}`;
const GRANTS: Permission[] = [{ perm: "project:read" }, { perm: "project:write" }];
const MCP_ID = "01mcp00000000000000000000a";
const mcp = (more: Partial<Principal> = {}): Principal => ({ kind: "mcp", id: MCP_ID, scopes: defaultScopes("local").filter((s) => s.startsWith("project.") || s.startsWith("plugin.read")), projects: "*", branches: "*", human: false, ...more });

const cleanups: Array<() => Promise<void> | void> = [];
afterEach(async () => {
  for (const c of cleanups.splice(0).reverse()) await c();
  await closeColdRigs();
});

type Handler = (payload: unknown, options: object) => Effect.Effect<unknown, FinError>;

interface Rig {
  readonly cold: ColdRig;
  readonly projects: ProjectRegistryShape;
  readonly projectId: string;
  readonly ids: Readonly<Record<string, string>>;
  /** Every `tx.commit` that reached the handler, with the host's commit options. */
  readonly commits: Array<{ readonly tx: Record<string, unknown>; readonly host: HostCommit | undefined }>;
  readonly kind: KindSpec;
  /** Binds `p` to the connection the commit goes through (the live invoker). */
  as(p: Principal): void;
  /** An import of `probe` (the probe's `args.probe`) as the connection's invoker. */
  run(probe: Record<string, unknown>, o?: { dryRun?: boolean; grants?: ReadonlyArray<Permission>; decided?: RunDecision }): Promise<Exit.Exit<PluginCommandRunResult, FinError>>;
  head(): Promise<number>;
  commit(t: Record<string, unknown>): Promise<CommittedTx>;
  /** The import jobs, newest last. */
  jobs(): JobView[];
  /** Resolves with the job of the run's next submit, once the engine took it (its snapshot is then held). */
  nextSubmit(): Promise<JobView>;
  /** Opens the probe's gate `name`. */
  open(name: string): void;
  /** Writes the answer the probe reads from `name` once its gate opened. */
  answer(name: string, ops: unknown[]): void;
  /** A restart's re-run of the kind's `onSucceeded` for `job` (its run and hold gone), with its persisted host state. */
  rerun(job: JobView, result: unknown): Promise<Exit.Exit<unknown, FinError>>;
}

interface RigOptions {
  readonly protectedBranches?: ReadonlyArray<string>;
  readonly authorOf?: (p: Principal) => string;
  /** The engine the run submits to, waits on, reads and cancels with. */
  readonly engine?: (e: ColdRig["engine"]) => Pick<ColdRig["engine"], "submit" | "wait" | "get" | "cancel">;
  /** The invoker's `tx.commit` as the run gets it. */
  readonly commit?: (c: CommitAsInvoker) => CommitAsInvoker;
  /** The engine's clock (a `TestClock` drives its hook bounds and the import's pre-write bound). */
  readonly clock?: Clock.Clock;
  /** Holds the store call once it started, inside an uninterruptible part (a native write in flight). */
  readonly stall?: () => Promise<void>;
  /** Fails `tx.commit` after the store wrote (a kept invoker's read cursor that did not move). */
  readonly afterWrite?: () => FinError;
  /** The registry's commit gate (`RegistryOptions.commitGate`): asked by every commit before its branch lock. */
  readonly commitGate?: () => Promise<void>;
  /** The run's record lookup (`tx.get`) fails. */
  readonly txGetFails?: boolean;
  /** `FileRunDeps.waitAgainAfter`: the pause before the run waits again for a job. */
  readonly waitAgainAfter?: () => Effect.Effect<void>;
}

async function rig(o: RigOptions = {}): Promise<Rig> {
  let files: ReturnType<typeof makeFileRun> | undefined;
  let tables: ColdRig["tables"] | undefined;
  let kind: KindSpec | undefined;
  const cold = await coldRig({
    ...(o.clock === undefined ? {} : { clock: o.clock }),
    manifest: { contributes: { fileCommands: [IMPORT] } },
    register: (r, host, serverData) => {
      kind = fileKind({ serverData, host, tables: { installedFull: (id) => tables?.installedFull(id) }, directions: { import: (ctx: FileOutputCtx) => files!.directions.import(ctx) } }) as unknown as KindSpec;
      r.registerKind(kind);
    },
  });
  tables = cold.tables;
  writeFileSync(join(probeDir(cold.serverData), "kinds.json"), JSON.stringify([{ kind: FILE_KIND, version: 1 }]));

  const scope = Effect.runSync(Scope.make());
  const gate = o.commitGate;
  const projects = await Effect.runPromise(Scope.provide(scope)(makeProjectRegistry(join(cold.serverData, "registry"), gate === undefined ? {} : { commitGate: (() => Effect.promise(gate)) as never })));
  cleanups.push(() => Effect.runPromise(Scope.close(scope, Exit.void)));
  const { projectId } = await Effect.runPromise(projects.create(join(cold.serverData, "p"), "Imports", "30"));
  const ids: Record<string, string> = {};
  for (const [rev, make] of [() => tx("t-asset", 0, [addAsset()]), (_: number, b: Record<string, string>) => tx("t-base", 1, [insert(0, 5, b["$a"])])].entries()) {
    Object.assign(ids, ((await Effect.runPromise(projects.commit(projectId, make(rev, ids)))) as CommittedTx).bindings);
  }

  // The connection the invoker calls on, and the chain over the real `tx.commit` (as `handlers.ts` serves it).
  const connections = new Connections("socket", () => "/sd/run/fin.sock");
  connections.attach(1, { close() {}, closeAfterReply() {}, terminate() {} });
  connections.get(1)!.principal = LOCAL;
  let live: Principal = LOCAL;
  cold.host.serve({
    live: (owner) => (owner.kind === live.kind && owner.id === live.id ? live : undefined),
    reach: { subtree: (_p, _root, _project, branch) => Effect.succeed(branch) },
    snapshot: (id, branch) => projects.snapshot(id, branch),
  });
  const commits: Rig["commits"] = [];
  const handlers: Record<string, Handler> = {
    "tx.commit": (payload, options) => {
      const { projectId: p, tx: t, generation } = payload as { projectId: string; tx: Record<string, unknown>; generation?: never };
      commits.push({ tx: t, host: hostCommitOf(options) });
      const sent = txToCommit(t, options, withoutVia);
      return Effect.flatMap(writeGuardOf(options), (guard): Effect.Effect<unknown, FinError> => {
        if ("dryRun" in sent) return Effect.succeed(sent);
        const write = projects.commit(p, sent.tx, generation, { ...actorFor(chainOf(options)!.principal, {}), guard, ...sent.meta }, undefined, sent.plan);
        const held = o.stall === undefined || sent.plan ? write : Effect.uninterruptible(Effect.andThen(Effect.promise(o.stall), write));
        return o.afterWrite === undefined || sent.plan ? held : Effect.andThen(held, () => Effect.fail(o.afterWrite!()));
      });
    },
  };
  const chainProjects = {
    isOpen: projects.isOpen,
    dirOf: projects.dirOf,
    indexedDirOf: projects.indexedDirOf,
    resolveBranch: projects.resolveBranch,
    branches: (id: string) => Effect.map(projects.branches(id, true), (r) => r.branches),
  };
  const chained = withChain(handlers, { connections, projects: chainProjects, reviews: { item: () => undefined, protectedBranches: () => o.protectedBranches ?? [] } }) as unknown as Record<string, Handler>;
  // The invoker's own `tx.commit`, on its connection, as `command-rpc.ts` builds it.
  const own: CommitAsInvoker = (p, t, generation, opts) =>
    chained["tx.commit"]!({ projectId: p, tx: t, ...(generation === undefined ? {} : { generation }) }, withHostCommit({ client: { id: 1 }, headers: {} }, opts)) as Effect.Effect<never, FinError>;
  const commit = o.commit?.(own) ?? own;
  const lookups = o.txGetFails === true ? { ...projects, txGet: () => Effect.fail(finError("INTERNAL", "the record lookup failed", {})) } : projects;
  // Each submit the run makes signals the test (`nextSubmit`) once the engine took it.
  const submitted: Array<(job: JobView) => void> = [];
  const base = o.engine?.(cold.engine) ?? cold.engine;
  // The engine is a class: its methods are bound one by one (a spread would drop them).
  const engine: Pick<ColdRig["engine"], "submit" | "wait" | "get" | "cancel" | "cancelRequested"> = {
    submit: (owner, spec) => Effect.tap(base.submit(owner, spec), (job) => Effect.sync(() => submitted.splice(0).forEach((f) => f(job)))),
    wait: (ids, opts) => base.wait(ids, opts),
    get: (id) => base.get(id),
    cancel: (id) => base.cancel(id),
    // The engine's state is the real engine's (a test's wrapper only shapes the run's calls).
    cancelRequested: (id) => cold.engine.cancelRequested(id),
  };
  files = makeFileRun({ host: cold.host, engine, projects: lookups, authorOf: o.authorOf ?? authorOf, ...(o.waitAgainAfter === undefined ? {} : { waitAgainAfter: o.waitAgainAfter }) });

  const src = realpathSync(mkdtempSync(join(tmpdir(), "fin-file-import-")));
  cleanups.push(() => rmSync(src, { recursive: true, force: true }));
  writeFileSync(join(src, "subs.srt"), SRT);
  return {
    cold,
    projects,
    projectId,
    ids,
    commits,
    kind: kind!,
    as(p) {
      live = p;
      connections.get(1)!.principal = p;
    },
    run: (probe, r = {}) =>
      Effect.runPromiseExit(
        files!.runImport(live, {
          projectId,
          plugin: { id: ID, version: VERSION, grants: [...(r.grants ?? GRANTS)] },
          command: IMPORT as never,
          args: { probe },
          source: { root: src, path: join(src, "subs.srt") },
          ...(r.dryRun === undefined ? {} : { dryRun: r.dryRun }),
          ...(r.decided === undefined ? {} : { decided: r.decided }),
          commit,
        }),
      ),
    head: async () => (await Effect.runPromise(projects.snapshot(projectId, "main"))).rev,
    commit: (t) => Effect.runPromise(projects.commit(projectId, t)) as Promise<CommittedTx>,
    nextSubmit: () => new Promise<JobView>((resolve) => submitted.push(resolve)),
    jobs: () => cold.engine.list({ limit: 50 }).jobs.filter((j) => j.kind === FILE_KIND).sort((a, b) => a.createdAt - b.createdAt || (a.id < b.id ? -1 : 1)),
    open: (name) => writeFileSync(join(probeDir(cold.serverData), name), ""),
    answer: (name, ops) => writeFileSync(join(probeDir(cold.serverData), name), JSON.stringify({ direction: "import", tx: { ops } })),
    rerun(job, result) {
      const row = cold.control.db.prepare("SELECT host FROM jobs WHERE id = ?").get(job.id) as { host: string | null } | undefined;
      const host = row?.host == null ? undefined : (JSON.parse(row.host) as unknown);
      const ctx = { job, result, items: new Map(), rerun: true, extra: {}, attempt: 1, ...(host === undefined ? {} : { host }), open: () => Promise.reject(new Error("unused")) };
      return Effect.runPromiseExit(kind!.onSucceeded!(ctx as never) as Effect.Effect<unknown, FinError>);
    },
  };
}

const value = <A>(e: Exit.Exit<A, FinError>): A => {
  if (Exit.isSuccess(e)) return e.value;
  throw new Error(`expected success, got ${JSON.stringify(Exit.findErrorOption(e))}`);
};
const errorOf = (e: Exit.Exit<unknown, FinError>): FinError | undefined => (Exit.isSuccess(e) ? undefined : (Exit.findErrorOption(e) as { value?: FinError }).value);
const answer = (ops: unknown[]) => ({ answer: { direction: "import", tx: { ops } } });

/** A promise the test opens. */
const latch = () => {
  let open!: () => void;
  const p = new Promise<void>((r) => (open = r));
  return { p, open };
};

/** Forks `r.run(probe)` held on gate `gate`, and resolves once its job is submitted (its snapshot held). */
async function heldRun(r: Rig, probe: Record<string, unknown>, o: { dryRun?: boolean } = {}): Promise<Fiber.Fiber<Exit.Exit<PluginCommandRunResult, FinError>>> {
  const submitted = r.nextSubmit();
  const fiber = Effect.runFork(Effect.promise(() => r.run(probe, o)));
  await submitted;
  return fiber;
}

describe("plugin.file import", () => {
  test(
    "import_commits_as_invoker_through_chain",
    async () => {
      const r = await rig({ protectedBranches: ["main"] });
      // A person keeps `branch.protected`: its import commits on `main`, as its own commit.
      const base = await r.head();
      const done = value(await r.run(answer([insert(5, 5, r.ids["$a"])])));
      expect(done).toMatchObject({ outcome: "accepted", rev: base + 1 });
      const [job] = r.jobs();
      // The import's txId is its job's id (a re-run's key), its author the invoker's, its `via` the host's.
      expect(done.txId).toBe(job!.id);
      const got = (await Effect.runPromise(r.projects.txGet(r.projectId, done.txId!))) as CommittedTx;
      expect(got.tx).toMatchObject({ via: { plugin: PLUGIN, command: "srt" }, author: "local:local", baseRev: base });
      expect(job).toMatchObject({ owner: { kind: "local", id: "local" }, via: { plugin: PLUGIN }, project: r.projectId, params: { command: "srt", direction: "import", snapshot: { rev: base } } });
      // It went through the chain's `tx.commit` with the host's options.
      expect(r.commits.at(-1)?.host).toMatchObject({ via: { plugin: PLUGIN, command: "srt" }, dryRun: false });
      // An MCP client's import is refused by its own `tx.commit` (5E: it may not commit to a
      // protected branch), and nothing is committed.
      r.as(mcp());
      const head = await r.head();
      const refused = errorOf(await r.run(answer([insert(10, 5, r.ids["$a"])])));
      expect(refused).toMatchObject({ code: "BRANCH_PROTECTED", details: { tag: "tx.commit", branch: "main" } });
      expect(await r.head()).toBe(head);
      expect(r.jobs().at(-1)).toMatchObject({ owner: { kind: "mcp", id: MCP_ID }, state: "failed" });
      expect(r.cold.host.calls.heldSnapshots()).toBe(0);
    },
    LONG,
  );

  test(
    "import_tx_checked_against_held_snapshot",
    async () => {
      const r = await rig();
      const base = await r.head();
      // A clip lands after the submit held `base`; the plugin's transaction deletes it. Live, the
      // op would apply; against the snapshot the plugin read, the clip does not exist.
      const fiber = await heldRun(r, { gate: "gate-held-938", answerFrom: "answer-held-938" });
      const between = await r.commit(tx("t-between", base, [insert(20, 2, r.ids["$a"])]));
      r.answer("answer-held-938", [{ op: "clip.delete", clip: between.bindings["$c"] }]);
      r.open("gate-held-938");
      const e = errorOf(await Effect.runPromise(Fiber.join(fiber)));
      expect(e?.code, JSON.stringify(e)).toBe("PLUGIN_TX_INVALID");
      expect(e?.details).toMatchObject({ name: `plugin:${ID}/srt` });
      expect(await r.head()).toBe(base + 1);
      expect(r.jobs().at(-1)).toMatchObject({ state: "failed", error: { code: "PLUGIN_TX_INVALID" } });
      // Nothing reached `tx.commit`.
      expect(r.commits).toHaveLength(0);
    },
    LONG,
  );

  test(
    "import_rebased_after_concurrent_commit",
    async () => {
      const r = await rig();
      const base = await r.head();
      const fiber = await heldRun(r, { gate: "gate-rebase-938", ...answer([insert(5, 5, r.ids["$a"])]) });
      const between = await r.commit(tx("t-between", base, [insert(0, 3, r.ids["$a"])]));
      expect(between.rev).toBe(base + 1);
      r.open("gate-rebase-938");
      const done = value(await Effect.runPromise(Fiber.join(fiber)));
      expect(done).toMatchObject({ outcome: "rebased", rev: base + 2 });
      const got = (await Effect.runPromise(r.projects.txGet(r.projectId, done.txId!))) as CommittedTx;
      // The plugin's base was the held rev; fin-core rebased it once over the commit in between.
      expect((r.jobs().at(-1)!.params as FileRun).snapshot?.rev).toBe(base);
      expect(got.tx.baseRev).toBe(base + 1);
      const items = ((await Effect.runPromise(r.projects.snapshot(r.projectId, "main"))).project as { timelines: Array<{ tracks: Array<{ items: unknown[] }> }> }).timelines[0]!.tracks[0]!.items;
      expect(items).toHaveLength(3);
      expect(r.cold.host.calls.heldSnapshots()).toBe(0);
    },
    LONG,
  );

  test(
    "empty_import_is_noop",
    async () => {
      const r = await rig();
      const base = await r.head();
      // The probe's default answer: an import with no ops.
      const done = value(await r.run({}));
      expect(done).toEqual({ outcome: "data", rev: base, ops: [] });
      expect(await r.head()).toBe(base);
      // Judged as the commit it would be (every stage of `tx.commit`), never written.
      expect(r.commits.at(-1)?.host).toMatchObject({ empty: true, dryRun: false });
      expect(await Effect.runPromise(r.projects.txGet(r.projectId, r.jobs().at(-1)!.id))).toBeNull();
    },
    LONG,
  );

  test(
    "dry_run_plans_only",
    async () => {
      const r = await rig();
      const base = await r.head();
      const ops = [insert(5, 5, r.ids["$a"])];
      const done = value(await r.run(answer(ops), { dryRun: true }));
      expect(done).toMatchObject({ outcome: "data", dryRun: true, rev: base, ops: [{ op: "clip.insert" }] });
      expect(await r.head()).toBe(base);
      expect(r.commits.at(-1)?.host).toMatchObject({ dryRun: true });
      expect(await Effect.runPromise(r.projects.txGet(r.projectId, r.jobs().at(-1)!.id))).toBeNull();
      // A dry run of an invalid transaction is refused as the commit would be.
      expect(errorOf(await r.run(answer([{ op: "clip.delete", clip: "c99" }]), { dryRun: true }))?.code).toBe("PLUGIN_TX_INVALID");
      // The store plans it: an op that applies to the held snapshot but conflicts with a commit
      // since is the plan's conflict, and nothing is written.
      const del = [{ op: "clip.delete", clip: r.ids["$c"] }];
      const fiber = await heldRun(r, { gate: "gate-plan-938", ...answer(del) }, { dryRun: true });
      await r.commit(tx("t-del", base, del));
      r.open("gate-plan-938");
      const planned = value(await Effect.runPromise(Fiber.join(fiber)));
      expect(planned).toMatchObject({ outcome: "conflict", rev: base, ops: del });
      expect(await r.head()).toBe(base + 1);
      expect(r.commits.at(-1)?.host).toMatchObject({ dryRun: true });
    },
    LONG,
  );

  test(
    "import_without_project_write_grant_refused",
    async () => {
      const r = await rig();
      // Not granted `project:write`: refused before any snapshot is held or any job runs.
      const e = errorOf(await r.run(answer([insert(5, 5, r.ids["$a"])]), { grants: [{ perm: "project:read" }] }));
      expect(e).toMatchObject({ code: "PLUGIN_PERMISSION_DENIED", details: { perm: "project:write", missing: "grant" } });
      // Granted, but its invoker cannot write.
      r.as(mcp({ scopes: ["project.read", "plugin.read"] }));
      expect(errorOf(await r.run(answer([])))).toMatchObject({ code: "PLUGIN_PERMISSION_DENIED", details: { perm: "project:write", missing: "invoker" } });
      expect(r.jobs()).toHaveLength(0);
      expect(r.commits).toHaveLength(0);
      expect(r.cold.host.calls.heldSnapshots()).toBe(0);
    },
    LONG,
  );

  test(
    "import_rerun_answers_the_earlier_commit_by_job_id",
    async () => {
      const r = await rig();
      const base = await r.head();
      const result = { direction: "import", tx: { ops: [insert(5, 5, r.ids["$a"])] } };
      const done = value(await r.run({ answer: result }));
      expect(done).toMatchObject({ outcome: "accepted", rev: base + 1 });
      const job = r.jobs().at(-1)!;
      const commits = r.commits.length;
      // A restart re-runs `onSucceeded` for the job (its hold gone, its run gone): it finds the
      // commit keyed by the job's id and answers it, never committing again.
      expect(value(await r.rerun(job, result))).toEqual({ outcome: "accepted", txId: job.id, rev: base + 1 });
      expect(await r.head()).toBe(base + 1);
      expect(r.commits).toHaveLength(commits);
      // A run that committed nothing (a dry run) is refused on a re-run: it never commits without its run.
      value(await r.run({ answer: result }, { dryRun: true }));
      const e = errorOf(await r.rerun(r.jobs().at(-1)!, result));
      expect(e).toMatchObject({ code: "JOB_PARAMS_INVALID", details: { field: "snapshot" } });
      expect(await r.head()).toBe(base + 1);
      expect(r.commits).toHaveLength(commits + 1);
    },
    LONG,
  );

  // Review of #938, finding 1 (replay): a record under the job's txId that is not this import's
  // (another author's, or one with no plugin provenance) is never answered as its commit.
  test(
    "import_replay_refuses_a_record_it_did_not_make",
    async () => {
      const r = await rig();
      const result = { direction: "import", tx: { ops: [insert(5, 5, r.ids["$a"])] } };
      for (const author of ["test", "local:local"]) {
        // The run stopped before it committed (here: a dry run, which writes nothing).
        value(await r.run({ answer: result }, { dryRun: true }));
        const job = r.jobs().at(-1)!;
        const foreign = await r.commit({ ...tx(job.id, await r.head(), [insert(7, 1, r.ids["$a"])]), author });
        const e = errorOf(await r.rerun(job, result));
        expect(e, author).toMatchObject({ code: "IDEM_KEY_REUSED", details: { txId: job.id, rev: foreign.rev } });
      }
      // The import's author and provenance, on another branch than the one it ran on (#938 round 2, C).
      const other = ((await Effect.runPromise(r.projects.history(r.projectId, "branchCreate", { projectId: r.projectId, txId: "b-other-938", author: "local:local", name: "other", from: "main" }))) as { branchInfo: { id: string } }).branchInfo.id;
      value(await r.run({ answer: result }, { dryRun: true }));
      const job = r.jobs().at(-1)!;
      const otherHead = (await Effect.runPromise(r.projects.snapshot(r.projectId, other))).rev;
      const elsewhere = await r.commit({ ...tx(job.id, otherHead, [insert(7, 1, r.ids["$a"])]), author: "local:local", branch: other, via: { plugin: PLUGIN, command: "srt" } });
      expect(elsewhere.tx).toMatchObject({ branch: other, via: { plugin: PLUGIN, command: "srt" } });
      expect(errorOf(await r.rerun(job, result))).toMatchObject({ code: "IDEM_KEY_REUSED", details: { txId: job.id } });
    },
    LONG,
  );

  // Review of #938, finding 1 (live): the store answers a txId already committed with that
  // record, so a same-author commit under the job's id is not answered as the import's.
  test(
    "import_refuses_a_record_under_its_txid_it_did_not_make",
    async () => {
      const r = await rig();
      const base = await r.head();
      const fiber = await heldRun(r, { gate: "gate-idem-938", ...answer([insert(5, 5, r.ids["$a"])]) });
      const job = r.jobs()[0]!;
      await r.commit({ ...tx(job.id, base, [insert(9, 1, r.ids["$a"])]), author: "local:local" });
      r.open("gate-idem-938");
      const e = errorOf(await Effect.runPromise(Fiber.join(fiber)));
      expect(e, JSON.stringify(e)).toMatchObject({ code: "IDEM_KEY_REUSED", details: { txId: job.id } });
      expect(await r.head()).toBe(base + 1);
    },
    LONG,
  );

  // Review of #938, finding 2: an op with a key fin-core does not know is refused, as a command's is.
  test(
    "import_ops_with_unknown_fields_refused",
    async () => {
      const r = await rig();
      const base = await r.head();
      const e = errorOf(await r.run(answer([{ ...insert(5, 5, r.ids["$a"]), unexpected: 1 }])));
      expect(e?.code, JSON.stringify(e)).toBe("PLUGIN_TX_INVALID");
      expect(await r.head()).toBe(base);
      expect(r.commits).toHaveLength(0);
    },
    LONG,
  );

  // Review of #938, finding 3: the caller's timer fires while the commit is in flight, so the run
  // answers the commit, never PLUGIN_TIMEOUT.
  test(
    "import_answers_its_commit_after_the_caller_timeout",
    async () => {
      const [inCommit, release, deadline] = [latch(), latch(), latch()];
      let waits = 0;
      const r = await rig({
        // The first wait "times out" once the commit is in flight (the caller's timer).
        engine: (e) => ({
          submit: (o, s) => e.submit(o, s),
          get: (id) => e.get(id),
          // `deadline` opens once the wait has raised its WAIT_TIMEOUT.
          wait: (ids, opts) =>
            waits++ === 0 ? Effect.promise(() => inCommit.p).pipe(Effect.andThen(Effect.fail(finError("WAIT_TIMEOUT", "timed out", {}))), Effect.tapError(() => Effect.sync(() => deadline.open()))) : e.wait(ids, opts),
          cancel: (id) => e.cancel(id),
        }),
        // The commit is held until the test lets it go, after the caller's deadline passed.
        commit: (c) => (p, t, g, opts) => Effect.promise(async () => (inCommit.open(), await release.p)).pipe(Effect.andThen(c(p, t, g, opts))),
      });
      const base = await r.head();
      const fiber = Effect.runFork(Effect.promise(() => r.run(answer([insert(5, 5, r.ids["$a"])]))));
      await deadline.p;
      release.open();
      const done = value(await Effect.runPromise(Fiber.join(fiber)));
      expect(done).toMatchObject({ outcome: "accepted", rev: base + 1, txId: r.jobs()[0]!.id });
      expect(await r.head()).toBe(base + 1);
    },
    LONG,
  );

  // Review of #938, finding 4: an empty import's answer was never judged by `tx.commit` (here
  // refused: an MCP client on a protected branch); a re-run does not turn it into a success.
  test(
    "import_replay_of_an_unchecked_empty_import_refused",
    async () => {
      const r = await rig({ protectedBranches: ["main"] });
      r.as(mcp());
      expect(errorOf(await r.run({}))?.code).toBe("BRANCH_PROTECTED");
      const e = errorOf(await r.rerun(r.jobs().at(-1)!, { direction: "import", tx: { ops: [] } }));
      expect(e).toMatchObject({ code: "JOB_PARAMS_INVALID", details: { field: "snapshot" } });
    },
    LONG,
  );

  // Review of #938, optional 5: an author that cannot be resolved never leaves the snapshot held.
  test(
    "import_author_resolved_before_the_hold",
    async () => {
      const r = await rig({
        authorOf: () => {
          throw new Error("no author");
        },
      });
      expect(Exit.isFailure(await r.run({}))).toBe(true);
      expect(r.cold.host.calls.heldSnapshots()).toBe(0);
      expect(r.jobs()).toHaveLength(0);
    },
    LONG,
  );

  // Review of #938 round 4, A and B: the import's hook waits in the registry's commit gate (the
  // interruptible part before the branch lock) when the caller's deadline falls due. The run
  // cancels, finds the job in its hooks (its commit phase) and waits for its end with no deadline;
  // no timer interrupts the commit, past any hook bound on the engine's clock. Released, the
  // commit lands once, and the run's answer is the job's end.
  test(
    "import_waits_out_its_commit_past_the_caller_deadline",
    async () => {
      const tc = await testClock();
      cleanups.push(() => tc.close());
      const [atGate, openGate, fire, cancelled] = [latch(), latch(), latch(), latch()];
      let armed = false;
      let waits = 0;
      const r = await rig({
        clock: tc.clock,
        commitGate: async () => {
          if (!armed) return;
          armed = false;
          atGate.open();
          await openGate.p;
        },
        engine: (e) => ({
          submit: (o, s) => e.submit(o, s),
          get: (id) => e.get(id),
          // The caller's deadline, when the test fires it.
          wait: (ids, opts) => (waits++ === 0 ? Effect.promise(() => fire.p).pipe(Effect.andThen(Effect.fail(finError("WAIT_TIMEOUT", "timed out", {})))) : e.wait(ids, opts)),
          cancel: (id) => Effect.sync(() => cancelled.open()).pipe(Effect.andThen(e.cancel(id))),
        }),
      });
      const base = await r.head();
      armed = true;
      const fiber = Effect.runFork(Effect.promise(() => r.run(answer([insert(5, 5, r.ids["$a"])]))));
      await atGate.p;
      fire.open();
      await cancelled.p;
      // Past the kind's ceiling and any hook bound, the commit still waiting in the gate.
      await tc.adjust(2 * 3600 * 1000);
      const job = r.jobs()[0]!;
      expect((await Effect.runPromise(r.cold.engine.get(job.id))).state).toBe("running");
      openGate.open();
      const done = value(await Effect.runPromise(Fiber.join(fiber)));
      const end = await Effect.runPromise(r.cold.engine.get(job.id));
      expect(done).toMatchObject({ outcome: "accepted", rev: base + 1, txId: job.id });
      expect(end.state, JSON.stringify(end.error)).toBe("succeeded");
      expect(end.result).toEqual(done);
      expect(await r.head()).toBe(base + 1);
      expect(((await Effect.runPromise(r.projects.txGet(r.projectId, job.id))) as CommittedTx).tx).toMatchObject({ txId: job.id, via: { plugin: PLUGIN, command: "srt" } });
      expect(r.commits).toHaveLength(1);
    },
    LONG,
  );

  // Round 4, A: a wait that fails for another reason than its deadline re-reads the job: a job
  // that committed is answered by its end.
  test(
    "import_answers_its_commit_when_the_wait_fails",
    async () => {
      let waits = 0;
      const r = await rig({
        engine: (e) => ({
          submit: (o, s) => e.submit(o, s),
          get: (id) => e.get(id),
          // The job runs to its end, then the wait fails anyway (a lost connection to the engine).
          wait: (ids, opts) => (waits++ === 0 ? e.wait(ids, opts).pipe(Effect.andThen(Effect.fail(finError("INTERNAL", "the wait failed", {})))) : e.wait(ids, opts)),
          cancel: (id) => e.cancel(id),
        }),
      });
      const base = await r.head();
      const done = value(await r.run(answer([insert(5, 5, r.ids["$a"])])));
      const job = await Effect.runPromise(r.cold.engine.get(r.jobs()[0]!.id));
      expect(done).toMatchObject({ outcome: "accepted", rev: base + 1, txId: job.id });
      expect(job.result).toEqual(done);
      expect(await r.head()).toBe(base + 1);
    },
    LONG,
  );

  // Round 4, C: a refusal stays the refusal unless the record under the job's id is the import's
  // own: a foreign record there, or a lookup that fails, keeps the original error.
  test(
    "import_refusal_kept_unless_its_own_record_is_found",
    async () => {
      const r = await rig({ protectedBranches: ["main"] });
      r.as(mcp());
      const fiber = await heldRun(r, { gate: "gate-refused-938", ...answer([insert(5, 5, r.ids["$a"])]) });
      const job = r.jobs()[0]!;
      // Another writer's record under the job's id, before the import's refused commit.
      await r.commit({ ...tx(job.id, await r.head(), [insert(9, 1, r.ids["$a"])]), author: "test" });
      r.open("gate-refused-938");
      const e = errorOf(await Effect.runPromise(Fiber.join(fiber)));
      expect(e, JSON.stringify(e)).toMatchObject({ code: "BRANCH_PROTECTED", details: { tag: "tx.commit" } });
      // The lookup itself failing keeps the refusal too.
      const failing = await rig({ protectedBranches: ["main"], txGetFails: true });
      failing.as(mcp());
      const refused = errorOf(await failing.run(answer([insert(5, 5, failing.ids["$a"])])));
      expect(refused, JSON.stringify(refused)).toMatchObject({ code: "BRANCH_PROTECTED", details: { tag: "tx.commit" } });
    },
    LONG,
  );

  // Round 3, blocker 2: the edit is stored, then `tx.commit` fails (a kept invoker's read cursor
  // did not move): the import's own record is its answer, and the job's.
  test(
    "import_answers_its_commit_when_the_call_fails_after_the_write",
    async () => {
      const r = await rig({ afterWrite: () => finError("INTERNAL", "the read cursor did not move", {}) });
      const base = await r.head();
      const done = value(await r.run(answer([insert(5, 5, r.ids["$a"])])));
      const job = await Effect.runPromise(r.cold.engine.get(r.jobs()[0]!.id));
      expect(done).toMatchObject({ outcome: "accepted", rev: base + 1, txId: job.id });
      expect(job.state).toBe("succeeded");
      expect(await r.head()).toBe(base + 1);
    },
    LONG,
  );

  // Review of #938 round 2, B: a dry run whose plan the store answers with a record already under
  // the job's id (`deduped`) is someone else's commit, never the import's plan.
  test(
    "import_dry_run_refuses_a_record_under_its_txid",
    async () => {
      const r = await rig();
      const base = await r.head();
      const fiber = await heldRun(r, { gate: "gate-dry-idem-938", ...answer([insert(5, 5, r.ids["$a"])]) }, { dryRun: true });
      const job = r.jobs()[0]!;
      await r.commit({ ...tx(job.id, base, [insert(9, 1, r.ids["$a"])]), author: "local:local" });
      r.open("gate-dry-idem-938");
      const e = errorOf(await Effect.runPromise(Fiber.join(fiber)));
      expect(e, JSON.stringify(e)).toMatchObject({ code: "IDEM_KEY_REUSED", details: { txId: job.id } });
      expect(await r.head()).toBe(base + 1);
      // Round 3: a record with the import's own author, branch and provenance under its id is
      // still not its plan: the store answered it `deduped`.
      const again = await heldRun(r, { gate: "gate-dry-own-938", ...answer([insert(5, 5, r.ids["$a"])]) }, { dryRun: true });
      const second = r.jobs()[1]!;
      await r.commit({ ...tx(second.id, base + 1, [insert(11, 1, r.ids["$a"])]), author: "local:local", via: { plugin: PLUGIN, command: "srt" } });
      r.open("gate-dry-own-938");
      const own = errorOf(await Effect.runPromise(Fiber.join(again)));
      expect(own, JSON.stringify(own)).toMatchObject({ code: "IDEM_KEY_REUSED", details: { txId: second.id } });
      expect(await r.head()).toBe(base + 2);
    },
    LONG,
  );

  // Review of #938 rounds 5-7, 2: past the deadline the run waits for a job in its hooks; that
  // wait failing for another reason while the commit is still in flight keeps waiting for the
  // job's end. The pause before it waits again is the test's (no clock): the commit is let go
  // only once the run reached it.
  test(
    "import_answers_its_commit_when_the_second_wait_fails",
    async () => {
      const [inCommit, release, retried, go] = [latch(), latch(), latch(), latch()];
      let waits = 0;
      const r = await rig({
        engine: (e) => ({
          submit: (o, s) => e.submit(o, s),
          get: (id) => e.get(id),
          // The deadline once the commit is in flight; the second wait fails at once, the commit
          // still held; later waits are the engine's.
          wait: (ids, opts) => {
            const n = waits++;
            if (n === 0) return Effect.promise(() => inCommit.p).pipe(Effect.andThen(Effect.fail(finError("WAIT_TIMEOUT", "timed out", {}))));
            if (n === 1) return Effect.fail(finError("INTERNAL", "the wait failed", {}));
            return e.wait(ids, opts);
          },
          cancel: (id) => e.cancel(id),
        }),
        waitAgainAfter: () => Effect.promise(async () => (retried.open(), await go.p)),
        commit: (c) => (p, t, g, opts) => Effect.promise(async () => (inCommit.open(), await release.p)).pipe(Effect.andThen(c(p, t, g, opts))),
      });
      const base = await r.head();
      const fiber = Effect.runFork(Effect.promise(() => r.run(answer([insert(5, 5, r.ids["$a"])]))));
      await retried.p;
      expect(waits).toBe(2);
      release.open();
      go.open();
      const done = value(await Effect.runPromise(Fiber.join(fiber)));
      const job = await Effect.runPromise(r.cold.engine.get(r.jobs()[0]!.id));
      expect(done).toMatchObject({ outcome: "accepted", rev: base + 1, txId: job.id });
      expect(job.result).toEqual(done);
      expect(await r.head()).toBe(base + 1);
    },
    LONG,
  );

  // Review of #938 round 6, 1: the caller's deadline cancels a running worker, which still answers
  // a valid import in its cancel's grace (the engine's clock holds the grace open). A cancelled
  // import never commits: the handler refuses it, and the run answers from the job's end.
  test(
    "import_cancelled_before_its_hooks_never_commits",
    async () => {
      const tc = await testClock();
      cleanups.push(() => tc.close());
      const [started, cancelled] = [latch(), latch()];
      let waits = 0;
      const r = await rig({
        clock: tc.clock,
        engine: (e) => ({
          submit: (o, s) => e.submit(o, s),
          get: (id) => e.get(id),
          // The caller's deadline falls due once the worker runs.
          wait: (ids, opts) => (waits++ === 0 ? Effect.promise(() => started.p).pipe(Effect.andThen(Effect.fail(finError("WAIT_TIMEOUT", "timed out", {})))) : e.wait(ids, opts)),
          cancel: (id) => Effect.sync(() => cancelled.open()).pipe(Effect.andThen(e.cancel(id))),
        }),
      });
      // The worker's first progress: it runs. Its second: it got the host's cancel.
      const heard = latch();
      let progress = 0;
      const off = r.cold.engine.onEvent((ev) => {
        if (ev.type !== "progress") return;
        if (++progress === 1) started.open();
        else heard.open();
      });
      cleanups.push(off);
      const base = await r.head();
      const fiber = Effect.runFork(Effect.promise(() => r.run({ progress: true, gate: "gate-cancel-938", ...answer([insert(5, 5, r.ids["$a"])]) })));
      await cancelled.p;
      // Let the throttled progress event out (250 ms on the engine's clock, inside the 500 ms grace).
      await tc.adjust(250);
      await heard.p;
      const asked = r.jobs()[0]!;
      expect(r.cold.engine.cancelRequested(asked.id)).toBe(true);
      // The worker got its cancel; it answers anyway, inside the grace.
      r.open("gate-cancel-938");
      const e = errorOf(await Effect.runPromise(Fiber.join(fiber)));
      const job = await r.cold.wait(r.jobs()[0]!.id, LONG / 2);
      expect(e?.code, JSON.stringify(e)).toBe("PLUGIN_TIMEOUT");
      expect(job.state, JSON.stringify(job)).toBe("failed");
      expect(job.error).toMatchObject({ code: "JOB_CANCELLED" });
      expect(await r.head()).toBe(base);
      expect(r.commits).toHaveLength(0);
      expect(await Effect.runPromise(r.projects.txGet(r.projectId, job.id))).toBeNull();
    },
    LONG,
  );

  // Round 5, 5: the store's write is in flight (held inside its uninterruptible call) when the
  // caller's deadline falls due: the run waits for the job, whose end is the commit.
  test(
    "import_answers_its_in_flight_write_past_the_caller_deadline",
    async () => {
      const [inWrite, release, cancelled] = [latch(), latch(), latch()];
      let waits = 0;
      const r = await rig({
        stall: async () => (inWrite.open(), await release.p),
        engine: (e) => ({
          submit: (o, s) => e.submit(o, s),
          get: (id) => e.get(id),
          wait: (ids, opts) => (waits++ === 0 ? Effect.promise(() => inWrite.p).pipe(Effect.andThen(Effect.fail(finError("WAIT_TIMEOUT", "timed out", {})))) : e.wait(ids, opts)),
          cancel: (id) => Effect.sync(() => cancelled.open()).pipe(Effect.andThen(e.cancel(id))),
        }),
      });
      const base = await r.head();
      const fiber = Effect.runFork(Effect.promise(() => r.run(answer([insert(5, 5, r.ids["$a"])]))));
      await cancelled.p;
      release.open();
      const done = value(await Effect.runPromise(Fiber.join(fiber)));
      const job = await Effect.runPromise(r.cold.engine.get(r.jobs()[0]!.id));
      expect(done).toMatchObject({ outcome: "accepted", rev: base + 1, txId: job.id });
      expect(job.state).toBe("succeeded");
      expect(job.result).toEqual(done);
      expect(await r.head()).toBe(base + 1);
      expect(((await Effect.runPromise(r.projects.txGet(r.projectId, job.id))) as CommittedTx).tx).toMatchObject({ txId: job.id, via: { plugin: PLUGIN, command: "srt" } });
      expect(r.commits).toHaveLength(1);
    },
    LONG,
  );

  // Round 5, 5: the deadline falls due while the plugin still runs (held on a gate never opened):
  // the job is cancelled, nothing is committed, and the snapshot hold goes.
  test(
    "import_deadline_before_hooks_cancels_and_releases",
    async () => {
      // The engine's clock holds the cancel's grace open: a worker that ignores its cancel keeps
      // running, and the run must not wait on it (#938 round 8, 1).
      const tc = await testClock();
      cleanups.push(() => tc.close());
      const started = latch();
      let waits = 0;
      const r = await rig({
        clock: tc.clock,
        engine: (e) => ({
          submit: (o, s) => e.submit(o, s),
          get: (id) => e.get(id),
          // The deadline once the worker runs (its first progress).
          wait: (ids, opts) => (waits++ === 0 ? Effect.promise(() => started.p).pipe(Effect.andThen(Effect.fail(finError("WAIT_TIMEOUT", "timed out", {})))) : e.wait(ids, opts)),
          cancel: (id) => e.cancel(id),
        }),
      });
      const base = await r.head();
      cleanups.push(
        r.cold.engine.onEvent((ev) => {
          if (ev.type === "progress") started.open();
        }),
      );
      const e = errorOf(await r.run({ progress: true, gate: "gate-never-938", ...answer([insert(5, 5, r.ids["$a"])]) }));
      expect(e?.code, JSON.stringify(e)).toBe("PLUGIN_TIMEOUT");
      // The cancel was fired, not awaited: the run answered with the worker still in its grace;
      // past it the worker is stopped and the job ends cancelled.
      expect(r.cold.host.calls.heldSnapshots()).toBe(0);
      await tc.adjust(1000);
      const job = await r.cold.wait(r.jobs()[0]!.id, LONG / 2);
      expect(job.state).toBe("cancelled");
      expect(await r.head()).toBe(base);
      expect(r.commits).toHaveLength(0);
      expect(r.cold.host.calls.heldSnapshots()).toBe(0);
    },
    LONG,
  );

  // Review of #938 rounds 7-8: the deadline falls due with the import paused before it ran, and
  // the engine's write that would end it cancelled fails (reads still work). The run never waits
  // on it: the cancel is fired, the import disarmed, the timeout answered at once and the hold
  // released. Resumed later, the job runs and ends without committing.
  test(
    "import_cancel_that_fails_outside_the_hooks_is_answered",
    async () => {
      let waits = 0;
      const timeouts: number[] = [];
      const r = await rig({
        engine: (e) => ({
          submit: (o, s) => e.submit(o, s),
          get: (id) => e.get(id),
          // The first wait pauses the job (it has not run), then its deadline falls due.
          wait: (ids, opts) => (timeouts.push(opts.timeoutMs), waits++ === 0 ? e.pause({ job: ids[0]! }).pipe(Effect.andThen(Effect.fail(finError("WAIT_TIMEOUT", "timed out", {})))) : e.wait(ids, opts)),
          cancel: (id) => e.cancel(id),
        }),
      });
      await Effect.runPromise(r.cold.engine.pause({ all: true }));
      const store = (r.cold.engine as unknown as Engine).d.store;
      const transition = store.transition.bind(store);
      const failing = latch();
      store.transition = (id, to, patch) => {
        if (to === "cancelled") {
          failing.open();
          throw new Error("the job store's write failed");
        }
        return transition(id, to, patch);
      };
      cleanups.push(() => void (store.transition = transition));
      const base = await r.head();
      const e = errorOf(await r.run(answer([insert(5, 5, r.ids["$a"])])));
      expect(e?.code, JSON.stringify(e)).toBe("PLUGIN_TIMEOUT");
      expect(r.cold.host.calls.heldSnapshots()).toBe(0);
      // One wait, the run's own: none after the deadline.
      expect(waits).toBe(1);
      expect(timeouts).toEqual([600 * 1000]);
      await failing.p;
      const job = r.jobs()[0]!;
      expect((await Effect.runPromise(r.cold.engine.get(job.id))).state).toBe("paused");
      // The store works again and the job is resumed: it runs, and never commits.
      store.transition = transition;
      await Effect.runPromise(r.cold.engine.resume({ all: true }));
      await Effect.runPromise(r.cold.engine.resume({ job: job.id }));
      const end = await r.cold.wait(job.id, LONG / 2);
      expect(end.state, JSON.stringify(end)).toBe("failed");
      expect(await r.head()).toBe(base);
      expect(r.commits).toHaveLength(0);
      expect(await Effect.runPromise(r.projects.txGet(r.projectId, job.id))).toBeNull();
    },
    LONG,
  );

  // Review of #938 round 8, 2: a wait that fails while the commit is already in flight (the
  // hook waits in the registry's commit gate, past its `writing` mark): the answer is the job's
  // end, the commit, never the wait's error.
  test(
    "import_answers_its_commit_when_the_first_wait_fails_mid_write",
    async () => {
      const [atGate, openGate, failed] = [latch(), latch(), latch()];
      let armed = false;
      let waits = 0;
      const r = await rig({
        commitGate: async () => {
          if (!armed) return;
          armed = false;
          atGate.open();
          await openGate.p;
        },
        engine: (e) => ({
          submit: (o, s) => e.submit(o, s),
          get: (id) => e.get(id),
          wait: (ids, opts) =>
            waits++ === 0 ? Effect.promise(() => atGate.p).pipe(Effect.andThen(Effect.fail(finError("INTERNAL", "the wait failed", {}))), Effect.tapError(() => Effect.sync(() => failed.open()))) : e.wait(ids, opts),
          cancel: (id) => e.cancel(id),
        }),
      });
      const base = await r.head();
      armed = true;
      const fiber = Effect.runFork(Effect.promise(() => r.run(answer([insert(5, 5, r.ids["$a"])]))));
      await failed.p;
      openGate.open();
      const done = value(await Effect.runPromise(Fiber.join(fiber)));
      const job = await Effect.runPromise(r.cold.engine.get(r.jobs()[0]!.id));
      expect(done).toMatchObject({ outcome: "accepted", rev: base + 1, txId: job.id });
      expect(job.result).toEqual(done);
      expect(await r.head()).toBe(base + 1);
    },
    LONG,
  );

  // Round 8, 2, the other order: a wait that fails before the write started disarms the import:
  // the error is answered, and the job, let go afterwards, ends without committing.
  test(
    "import_wait_failure_before_the_write_disarms_it",
    async () => {
      const started = latch();
      let waits = 0;
      const r = await rig({
        engine: (e) => ({
          submit: (o, s) => e.submit(o, s),
          get: (id) => e.get(id),
          wait: (ids, opts) => (waits++ === 0 ? Effect.promise(() => started.p).pipe(Effect.andThen(Effect.fail(finError("INTERNAL", "the wait failed", {})))) : e.wait(ids, opts)),
          cancel: (id) => e.cancel(id),
        }),
      });
      cleanups.push(
        r.cold.engine.onEvent((ev) => {
          if (ev.type === "progress") started.open();
        }),
      );
      const base = await r.head();
      const e = errorOf(await r.run({ progress: true, gate: "gate-disarm-938", ...answer([insert(5, 5, r.ids["$a"])]) }));
      expect(e?.code, JSON.stringify(e)).toBe("INTERNAL");
      expect(r.cold.host.calls.heldSnapshots()).toBe(0);
      // The worker answers after the run gave up: refused (its cancel), or stopped by it.
      r.open("gate-disarm-938");
      const end = await r.cold.wait(r.jobs()[0]!.id, LONG / 2);
      expect(end.state, JSON.stringify(end)).not.toBe("succeeded");
      expect(await r.head()).toBe(base);
      expect(r.commits).toHaveLength(0);
    },
    LONG,
  );

  // Review of #938 round 9, 1: the first wait after the deadline dies (the job store's read
  // throws inside it, a defect, not a typed failure) while the commit is held, its write started:
  // the run waits again, and its answer is the commit.
  test(
    "import_answers_its_commit_when_a_wait_dies_mid_write",
    async () => {
      const [inCommit, release, threw, go] = [latch(), latch(), latch(), latch()];
      let waits = 0;
      let throwOnce = false;
      const r = await rig({
        engine: (e) => ({
          submit: (o, s) => e.submit(o, s),
          get: (id) => e.get(id),
          wait: (ids, opts) => {
            const n = waits++;
            if (n === 0) return Effect.promise(() => inCommit.p).pipe(Effect.andThen(Effect.fail(finError("WAIT_TIMEOUT", "timed out", {}))));
            // The next store read (the engine's own, inside this wait) throws once.
            if (n === 1) throwOnce = true;
            return e.wait(ids, opts);
          },
          cancel: (id) => e.cancel(id),
        }),
        waitAgainAfter: () => Effect.promise(() => go.p),
        commit: (c) => (p, t, g, opts) => Effect.promise(async () => (inCommit.open(), await release.p)).pipe(Effect.andThen(c(p, t, g, opts))),
      });
      const store = (r.cold.engine as unknown as Engine).d.store;
      const get = store.get.bind(store);
      store.get = (id) => {
        if (throwOnce) {
          throwOnce = false;
          threw.open();
          throw new Error("the job store's read failed");
        }
        return get(id);
      };
      cleanups.push(() => void (store.get = get));
      const base = await r.head();
      const fiber = Effect.runFork(Effect.promise(() => r.run(answer([insert(5, 5, r.ids["$a"])]))));
      await threw.p;
      release.open();
      go.open();
      const done = value(await Effect.runPromise(Fiber.join(fiber)));
      const job = await Effect.runPromise(r.cold.engine.get(r.jobs()[0]!.id));
      expect(done).toMatchObject({ outcome: "accepted", rev: base + 1, txId: job.id });
      expect(job.result).toEqual(done);
      expect(await r.head()).toBe(base + 1);
    },
    LONG,
  );

  // The #877 merge (8J Task 4 review): an import carries the egress decision of its call as a
  // command run does. The plugin decided on is checked again before any job (`pluginChanged`),
  // the call's one-time grant is spent at the submit, the job holds the decision (`host.egress`),
  // and its own commit is authorized (`HostCommit.authorized`), keyed to its job and run.
  test(
    "import_carries_its_egress_decision",
    async () => {
      const r = await rig();
      const decision = (version: string) => ({ plugin: ID, version, grants: grantsDigest(GRANTS), entry: "srt", basis: { kind: "none" as const } });
      // Another version than the installed one: refused before any job, the grant kept.
      let spent = 0;
      const changed = errorOf(await r.run(answer([insert(5, 5, r.ids["$a"])]), { decided: { authorization: decision("0.9.0"), spend: () => void spent++ } }));
      expect(changed).toMatchObject({ code: "CONFLICT", details: { reason: "pluginChanged" } });
      expect(spent).toBe(0);
      expect(r.jobs()).toHaveLength(0);
      // The installed plugin: the job carries the decision, its commit the run's authorization.
      const base = await r.head();
      const done = value(await r.run(answer([insert(5, 5, r.ids["$a"])]), { decided: { authorization: decision(VERSION), spend: () => void spent++ } }));
      expect(done).toMatchObject({ outcome: "accepted", rev: base + 1 });
      expect(spent).toBe(1);
      const job = r.jobs()[0]!;
      const row = r.cold.control.db.prepare("SELECT host FROM jobs WHERE id = ?").get(job.id) as { host: string };
      expect((JSON.parse(row.host) as { egress?: unknown }).egress).toEqual(decision(VERSION));
      expect(r.commits.at(-1)?.host?.authorized).toEqual({ job: job.id, principal: { kind: "local", id: "local" }, plugin: PLUGIN, command: "srt", projectId: r.projectId, branch: "main" });
      // A run with no decision (a person's) authorizes nothing.
      value(await r.run(answer([insert(30, 1, r.ids["$a"])])));
      expect(r.commits.at(-1)?.host?.authorized).toBeUndefined();
    },
    LONG,
  );
});

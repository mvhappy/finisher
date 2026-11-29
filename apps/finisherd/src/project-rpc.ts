// The `project.*`, `tx.*`, `snapshot.get`, `ops.subscribe` and `patches.subscribe` handlers
// (contracts' `rpc/project.ts`) as a handler module over the server's one context (#230).
// `project.list` is `project-list-rpc.ts`'s.
import { isDryRunCommit } from "@finisher/contracts";
import type { CommittedTx } from "@finisher/core-types";
import { Effect, Stream } from "effect";
import { chainOf } from "./chain/chain.ts";
import { withoutVia } from "./chain/client-via.ts";
import { toFinError } from "./errors.ts";
import { placingCommit } from "./agent/workspace/place.ts";
import { seedFirstWrite } from "./branch-seen.ts";
import { requireAbsoluteOpt } from "./paths.ts";
import { patchStream } from "./patch-stream.ts";
import { byIdAnswer, createProject, openTarget } from "./project-list.ts";
import { txToCommit } from "./plugins/host/commit-channel.ts";
import { type HandlerCtx, handlersOf } from "./handler-ctx.ts";

/** This feature's `FinRpcs` handlers over the server's one context (#230; listed in `generated/handlers-index.ts`). */
export const rpcHandlers = (ctx: HandlerCtx) => {
  const { registry, engine, agents, placing, admin, guard, withMeta, withCredential, vetted, projects, mediaProxy } = ctx;
  return handlersOf({
    // Paths are absolute and normalised, or `INVALID_PATH` (5A Decision 35), counted in rpc.stats.
    "project.create": ({ dir, name, rate, idemKey }) =>
      guard("project.create", createProject(admin.control.serverData, { dir, name, rate, idemKey }, registry.create)), // without `dir`: in the server's project folder (#318)
    // The chain resolved `dir` to its real path and read the project it names: the registry
    // opens only that project, and only attaches when loading needed a scope not checked (H2).
    "project.open": ({ dir, relocate, projectId }, options) =>
      guard(
        "project.open",
        Effect.flatMap(openTarget(dir, projectId, chainOf(options)?.openedProject), (d) => {
          const c = chainOf(options);
          return byIdAnswer(projectId, registry.open(d, relocate, { projectId: c?.openedProject, attachOnly: c?.facts.attached === true }));
        }).pipe(
          // A project open means looks are coming: a media worker is started now (a family or
          // a pool that cannot, or an engine that is closing, is nothing the caller needs).
          Effect.tap(() => Effect.ignore(engine.warm("media"))),
        ),
      ),
    // The chain strips a client's `via` (backstop); the plugin host's commit (sp8b Task 9) adds its own or, dry, commits nothing. `dryRun`: the store's plan,
    // no gate, vet or publishing (a committed txId's is that commit, `deduped: true`, #617). `expectRev` (7G) rides in the meta. No `workspace/` asset path (7G Task 10, plans too); a real commit marks `committedAt`.
    // The meta carries the `seenGeneration` of the tx's `seenRev` (arch D41, #634): the chain's stamp or the host's pin, else the client's own (a person's `fin`, #303 Task 8); the cursor moves by the own-records rule before the vet.
    "tx.commit": (payload, options) => {
      const { projectId, tx, generation, expectRev, seenGeneration } = payload;
      const sent = txToCommit(tx, options, withoutVia);
      const plan = isDryRunCommit(payload) || ("plan" in sent && sent.plan);
      const vet = (c: CommittedTx) => (plan ? Effect.void : (vetted?.committed(projectId, chainOf(options)?.principal, c) ?? Effect.void));
      return guard("tx.commit", withMeta(options, (m) => ("dryRun" in sent ? Effect.succeed(sent as never) : Effect.tap(placingCommit(placing, projectId, sent.tx, registry.commit(projectId, sent.tx, generation, { ...m, ...(seenGeneration === undefined ? {} : { seenGeneration }), ...sent.meta, ...(expectRev === undefined ? {} : { expectRev }) }, { principal: chainOf(options)?.principal, projects }, plan), { plan }), (c) => seedFirstWrite(agents.store.cursors, options, plan, c, vet(c))))));
    },
    "snapshot.get": ({ projectId, branch }) => guard("snapshot.get", registry.snapshot(projectId, branch)),
    // Errors (unknown project, bad range) travel in the stream's error channel.
    "ops.subscribe": ({ projectId, branch, fromRev, generation }) =>
      registry
        .subscribe(projectId, branch, fromRev, generation)
        .pipe(Stream.catchDefect((defect) => Stream.fail(toFinError(defect)))),
    "patches.subscribe": ({ projectId, branch, fromRev, generation }) => patchStream(registry.subscribe, projectId, branch, fromRev, generation).pipe(Stream.catchDefect((defect) => Stream.fail(toFinError(defect)))),
    "project.events": ({ projectId }) =>
      registry.events(projectId).pipe(Stream.catchDefect((defect) => Stream.fail(toFinError(defect)))),
    // 6E Task 29: with the automatic refreshes since the project opened here (`fin status`'s `autoRefreshed`).
    "project.status": ({ projectId }) => guard("project.status", Effect.map(registry.status(projectId), (s) => ({ ...s, autoRefreshed: mediaProxy?.refreshed?.(projectId) ?? [] }))),
    "project.close": ({ projectId }) => guard("project.close", registry.close(projectId)),
    // `branch` names the lease taken over (U2 stage 3 Task 12): default `main`; the engine resolves a name.
    "project.takeover": ({ projectId, confirm, branch }) => guard("project.takeover", registry.takeover(projectId, confirm, branch ?? "main")),
    "project.verify": ({ projectId }) => guard("project.verify", registry.verify(projectId)),
    "project.rebuild": ({ projectId }) => guard("project.rebuild", registry.rebuild(projectId)),
    "project.compact": ({ projectId }) => guard("project.compact", registry.compact(projectId)),
    "project.recover": (payload, options) =>
      guard(
        "project.recover",
        Effect.andThen(
          requireAbsoluteOpt("importDir", payload.importDir),
          withMeta(options, (m) => registry.history(payload.projectId, "recover", payload, m)),
        ),
      ),
    // Not records, but changes a revoked credential must not make either (L1): the guard's credential.
    "project.acknowledgeRewind": ({ projectId, branch, generation }, options) =>
      guard(
        "project.acknowledgeRewind",
        withCredential(options, (meta) => Effect.map(registry.acknowledgeRewind(projectId, branch, generation, meta), (acknowledged) => ({ acknowledged }))),
      ),
    "project.acknowledgeSalvage": ({ projectId, copy }, options) =>
      guard("project.acknowledgeSalvage", withCredential(options, (meta) => Effect.map(registry.acknowledgeSalvage(projectId, copy, meta), (acknowledged) => ({ acknowledged })))),
    "tx.get": ({ projectId, txId }) => guard("tx.get", registry.txGet(projectId, txId)),
  });
};

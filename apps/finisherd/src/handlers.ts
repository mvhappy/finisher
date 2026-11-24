// `FinRpcs` handlers. Every failure reaches the client as `FinError { code, message, details, fix }`.
import { FinRpcs, isDevice, isDryRunCommit } from "@finisher/contracts";
import { Effect, Stream } from "effect";
import { envMoved } from "./env/descriptor.ts";
import { chainOf, withChain } from "./chain/chain.ts";
import { byIdAnswer, createProject, openTarget } from "./project-list.ts";
import { patchStream } from "./patch-stream.ts";
import { withoutVia } from "./chain/client-via.ts";
import { toFinError } from "./errors.ts";
import { placingCommit } from "./agent/workspace/place.ts";
import { seedFirstWrite } from "./branch-seen.ts";
import { chainJobs } from "./jobs/rpc.ts";
import { requireAbsoluteOpt } from "./paths.ts";
import { dropPayload, metaJson } from "./history.ts";
import { askerOf } from "./plugins/rpc.ts";
import { txToCommit } from "./plugins/host/commit-channel.ts";
import type { CommittedTx } from "@finisher/core-types";
import { assembleHandlers, type HandlerCtx, handlersOf, makeHandlerCtx } from "./handler-ctx.ts";
import { HANDLER_MODULES } from "./generated/handlers-index.ts";

/** The RPC tags this server implements, and those plus the features `server.hello` advertises (`server-rpc.ts`). */
export { CAPABILITIES, RPC_TAGS } from "./server-rpc.ts";

/** The audit's word for a purge selector (never the project id or the date). */
const purgeReason = (selector: unknown): string =>
  selector === "all" ? "all" : selector !== null && typeof selector === "object" && "before" in selector ? "before" : "project";

/** The handlers still written here, over one transport's context (#230 Task 6 moves them into feature modules). */
export const inlineHandlers = (ctx: HandlerCtx) => {
  const { registry, diagnostics, connections, engine, agents, placing, admin, principalOf, guard, withMeta, withCredential, auditAs, vetted, projects } = ctx;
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
    "tx.commit": (payload, options) => {
      const [{ projectId, tx, generation, expectRev }, plan] = [payload, isDryRunCommit(payload)];
      const sent = txToCommit(tx, options, withoutVia);
      const vet = (c: CommittedTx) => (plan ? Effect.void : (vetted?.committed(projectId, chainOf(options)?.principal, c) ?? Effect.void));
      return guard("tx.commit", withMeta(options, (m) => ("dryRun" in sent ? Effect.succeed(sent as never) : Effect.tap(placingCommit(placing, projectId, sent.tx, registry.commit(projectId, sent.tx, generation, expectRev === undefined ? m : { ...m, expectRev }, { principal: chainOf(options)?.principal, projects }, plan), { plan }), (c) => Effect.andThen(vet(c), seedFirstWrite(agents.store.cursors, options, plan))))));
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
    "project.status": ({ projectId }) => guard("project.status", registry.status(projectId)),
    "project.close": ({ projectId }) => guard("project.close", registry.close(projectId)),
    "project.takeover": ({ projectId, confirm }) => guard("project.takeover", registry.takeover(projectId, confirm)),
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
    // 5E: a rejection that outlives the review. Audited with a count only: no review text, no txIds.
    "history.drop": (payload, options) =>
      guard(
        "history.drop",
        Effect.tap(
          withMeta(options, (m) => registry.history(payload.projectId, "drop", dropPayload(payload), m)),
          () => Effect.sync(() => (payload.dryRun === true ? undefined : auditAs(options, "history.drop", { count: (payload.drops?.length ?? 0) + (payload.undrops?.length ?? 0) }))),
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
    "diagnostics.status": () => guard("diagnostics.status", diagnostics.status()),
    // Content only on explicit request (`content: true`, a person present, #242); otherwise, and for a caller
    // that is not a person, it is removed (Decision 22; owner decision, review of Task 7 L4).
    "diagnostics.export": (req, options) => guard("diagnostics.export", diagnostics.export(req, !askerOf(options).present || req.content !== true)),
    "diagnostics.purge": ({ selector }, options) =>
      guard(
        "diagnostics.purge",
        Effect.tap(diagnostics.purge(selector), () =>
          Effect.sync(() => auditAs(options, "diagnostics.purge", { reason: purgeReason(selector) })),
        ),
      ),
    "diagnostics.project": ({ projectId, collect }, options) =>
      guard(
        "diagnostics.project",
        // Through the registry's `on` (NODE-5): counted as a call, retried on a reopened engine, evicting a dead one.
        withCredential(options, (meta) => registry.on<{ project: string; collect: "default" | "never" }>(projectId, (engine) => engine.setCollect(collect, metaJson(meta)))),
      ),
    "diagnostics.consent": ({ purpose, value }, options) =>
      guard(
        "diagnostics.consent",
        Effect.tap(diagnostics.consent(principalOf(options), purpose, value), () => Effect.sync(() => auditAs(options, "consent.change", { purpose, value }))),
      ),
    "diagnostics.record": (req, options) =>
      guard(
        "diagnostics.record",
        diagnostics.record({ principal: principalOf(options), connection: `${connections.transport}:${options.client.id}` }, req, options.headers),
      ),
  });
};

/** Every handler module and, last, the handlers still written here; `assembleHandlers` refuses a tag two of them answer. */
export const SERVED_MODULES = [...HANDLER_MODULES, ["handlers.ts", inlineHandlers]] as const;

/**
 * The handlers of one transport, over its context (`makeHandlerCtx`, `handler-ctx.ts`): built once
 * per transport (`Layer.fresh`), with that transport's `Connections`. Every RPC passes the
 * middleware chain first (`withChain`, 5A Task 5): authentication, resolvers, scopes, reach and
 * policy; every write takes the chain's guard to the store (`withMeta`).
 */
export const HandlersLive = FinRpcs.toLayer(
  Effect.gen(function* () {
    const ctx = yield* makeHandlerCtx;
    const { connections, projects, jobEngine, reviews, audit, guard, credentials, hooks, policies, agentAsk, environment, agents, registry, pluginCommands } = ctx;
    const served = withChain(FinRpcs.of(assembleHandlers(SERVED_MODULES, ctx)), {
      connections,
      projects,
      jobs: chainJobs(jobEngine),
      reviews: reviews.chain,
      gate: reviews.gate,
      audit,
      timed: guard,
      touch: (p) => credentials.touch(p.id),
      hooks,
      policies,
      agentAsk,
      // Copied or moved server data refuses devices until its owner decides (5B Decision 31).
      refuse: (p) => (isDevice(p) && environment.state() === "moved" ? envMoved() : undefined),
      seen: { cursorOf: (a, p, b) => agents.store.cursors.get(a, p, b), resolveBranch: registry.resolveBranch }, // arch D41: an agent write's `seenRev`
      pluginCommands: { writes: (p, name) => (pluginCommands === undefined ? Effect.succeed(undefined) : pluginCommands.registry.writes(p, name)) },
    });
    ctx.chained.current = served as unknown as typeof ctx.chained.current;
    return served;
  }),
);

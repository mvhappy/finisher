// `FinRpcs` handlers. Every failure reaches the client as `FinError { code, message, details, fix }`.
import { FinRpcs, isDevice } from "@finisher/contracts";
import { Effect } from "effect";
import { envMoved } from "./env/descriptor.ts";
import { withChain } from "./chain/chain.ts";
import { chainJobs } from "./jobs/rpc.ts";
import { assembleHandlers, makeHandlerCtx } from "./handler-ctx.ts";
import { HANDLER_MODULES } from "./generated/handlers-index.ts";

/** The RPC tags this server implements, and those plus the features `server.hello` advertises (`server-rpc.ts`). */
export { CAPABILITIES, RPC_TAGS } from "./server-rpc.ts";

/**
 * The handlers of one transport, over its context (`makeHandlerCtx`, `handler-ctx.ts`): built once
 * per transport (`Layer.fresh`), with that transport's `Connections`. Every RPC passes the
 * middleware chain first (`withChain`, 5A Task 5): authentication, resolvers, scopes, reach and
 * policy; every write takes the chain's guard to the store (`withMeta`). Every handler is a
 * module's (`rpcHandlers(ctx)`, listed in `generated/handlers-index.ts`); this file holds none.
 */
export const HandlersLive = FinRpcs.toLayer(
  Effect.gen(function* () {
    const ctx = yield* makeHandlerCtx;
    const { connections, projects, jobEngine, reviews, audit, guard, credentials, hooks, policies, agentAsk, environment, agents, registry, pluginCommands, pluginFiles } = ctx;
    const served = withChain(FinRpcs.of(assembleHandlers(HANDLER_MODULES, ctx)), {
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
      // A file command (8L Task 7) shares the namespace: an import writes, as a command that does.
      pluginCommands: { writes: (p, name) => (pluginCommands === undefined ? Effect.succeed(undefined) : Effect.flatMap(pluginCommands.registry.writes(p, name), (w) => (w !== undefined || pluginFiles === undefined ? Effect.succeed(w) : pluginFiles.registry.writes(p, name)))) },
    });
    ctx.chained.current = served as unknown as typeof ctx.chained.current;
    return served;
  }),
);

// `FinRpcs` handlers. Every failure reaches the client as `FinError { code, message, details, fix }`.
import { FinRpcs, isDevice } from "@finisher/contracts";
import { Effect } from "effect";
import { envMoved } from "./env/descriptor.ts";
import { chainOf, withChain } from "./chain/chain.ts";
import { chainJobs } from "./jobs/rpc.ts";
import { dropPayload } from "./history.ts";
import { assembleHandlers, type HandlerCtx, handlersOf, makeHandlerCtx } from "./handler-ctx.ts";
import { HANDLER_MODULES } from "./generated/handlers-index.ts";

/** The RPC tags this server implements, and those plus the features `server.hello` advertises (`server-rpc.ts`). */
export { CAPABILITIES, RPC_TAGS } from "./server-rpc.ts";

/** The handlers still written here, over one transport's context (#230 Task 6 moves them into feature modules). */
export const inlineHandlers = (ctx: HandlerCtx) => {
  const { registry, guard, withMeta, auditAs } = ctx;
  return handlersOf({
    // 5E: a rejection that outlives the review. Audited with a count only: no review text, no txIds.
    "history.drop": (payload, options) =>
      guard(
        "history.drop",
        Effect.tap(
          withMeta(options, (m) => registry.history(payload.projectId, "drop", dropPayload(payload), m)),
          () => Effect.sync(() => (payload.dryRun === true ? undefined : auditAs(options, "history.drop", { count: (payload.drops?.length ?? 0) + (payload.undrops?.length ?? 0) }))),
        ),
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

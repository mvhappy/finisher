// The customise feature's handler module (8I Task 10): `customise.get`, `customise.names` and
// `customise.set` (`handlers.ts`) over the customisation service `server.ts` provides
// (`CustomiseTag`, `wiring.ts`). A server that does not wire it (a test server) answers each call
// `INTERNAL {reason: customiseNotWired}`.
import { Effect } from "effect";
import { chainOf } from "../chain/chain.ts";
import { finError } from "../errors.ts";
import type { HandlerCtx } from "../handler-ctx.ts";
import { personPresent } from "../principal.ts";
import { customiseHandlers } from "./handlers.ts";

const notWired = (tag: string) => () => Effect.fail(finError("INTERNAL", `${tag}: customisation is not available on this server`, { reason: "customiseNotWired" }));

export const rpcHandlers = (ctx: HandlerCtx) => {
  const c = ctx.customise;
  if (c === undefined) return { "customise.get": notWired("customise.get"), "customise.names": notWired("customise.names"), "customise.set": notWired("customise.set") };
  // Whether a person is present: the chain's origin, as its human-only rules ask (#242); no chain
  // origin (a call outside the chain) is not present, failing closed.
  const presentOf = (options: object) => {
    const chain = chainOf(options);
    return chain?.origin !== undefined && personPresent(ctx.principalOf(options), chain.origin);
  };
  // A project's folder as the chain captured and authorized it (`projectReach`): the handler reads
  // and writes there; none captured, none used (fail closed).
  const authorizedDir = (options: object, projectId: string) => chainOf(options)?.facts.projectDirs?.[projectId];
  return customiseHandlers({ guard: ctx.guard, sources: c.sources, writer: c.writer, principalOf: ctx.principalOf, presentOf, authorizedDir, audit: ctx.audit, log: c.log });
};

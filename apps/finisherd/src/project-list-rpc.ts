// `project.list` (arch D50, `project-list.ts`) as a handler module over the server's one context (#230).
import type { HandlerCtx } from "./handler-ctx.ts";
import { projectListHandlers } from "./project-list.ts";

/** This feature's `FinRpcs` handlers over the server's one context (#230; listed in `generated/handlers-index.ts`). */
export const rpcHandlers = (ctx: HandlerCtx) => projectListHandlers({ guard: ctx.guard, registry: ctx.registry, posters: { tokens: ctx.capTokens, cache: () => ctx.mediaCache.cache }, principalOf: ctx.principalOf });

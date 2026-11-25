// `branch.seen` and `branch.seen.ack` (arch D41, #303; `branch-seen.ts`) as a handler module over
// the server's one context (#230).
import { branchSeenHandlers } from "./branch-seen.ts";
import { stampedAuthor } from "./chain/policy.ts";
import type { HandlerCtx } from "./handler-ctx.ts";

/** This feature's `FinRpcs` handlers over the server's one context (#230; listed in `generated/handlers-index.ts`). */
export const rpcHandlers = (ctx: HandlerCtx) => {
  const { registry } = ctx;
  return branchSeenHandlers({ guard: ctx.guard, principalOf: ctx.principalOf, authorOf: (p) => stampedAuthor(p, ctx.hooks), cursors: ctx.agents.store.cursors, resolveBranch: registry.resolveBranch, summary: (projectId, b, from, upTo, reader) => registry.on(projectId, (e) => e.branchSeen(b, from, upTo, reader)) }); // arch D41 (#303)
};

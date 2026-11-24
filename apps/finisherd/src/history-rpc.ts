// The `branch.*` and `history.*` handlers (contracts' `rpc/history.ts`) as a handler module over the
// server's one context (#230): branches, undo and redo, checkpoints, merges, cherry-picks, reverts
// and the log. `branch.seen*` is `branch-seen-rpc.ts`'s; `history.drop` is a review RPC.
import { observingArchive, observingMerge } from "./reviews/conflicts.ts";
import { principalKey } from "./reviews/workflow.ts";
import { type HandlerCtx, handlersOf } from "./handler-ctx.ts";

/** This feature's `FinRpcs` handlers over the server's one context (#230; listed in `generated/handlers-index.ts`). */
export const rpcHandlers = (ctx: HandlerCtx) => {
  const { registry, reviews, principalOf, guard, withMeta } = ctx;
  return handlersOf({
    "branch.create": (payload, options) =>
      guard("branch.create", withMeta(options, (m) => registry.history(payload.projectId, "branchCreate", payload, m))),
    "branch.list": ({ projectId, all }) => guard("branch.list", registry.branches(projectId, all === true)),
    "branch.set": (payload, options) =>
      guard("branch.set", withMeta(options, (m) => registry.history(payload.projectId, "branchSet", payload, m).pipe(observingArchive(reviews.workflow, principalKey(principalOf(options)), payload)))),
    "history.undo": (payload, options) =>
      guard("history.undo", withMeta(options, (m) => registry.history(payload.projectId, "undo", payload, m))),
    "history.redo": (payload, options) =>
      guard("history.redo", withMeta(options, (m) => registry.history(payload.projectId, "redo", payload, m))),
    "history.checkpoint": (payload, options) =>
      guard("history.checkpoint", withMeta(options, (m) => registry.history(payload.projectId, "checkpoint", payload, m))),
    "history.merge": (payload, options) =>
      guard("history.merge", withMeta(options, (m) => registry.history(payload.projectId, "merge", payload, m).pipe(observingMerge(reviews.workflow, principalKey(principalOf(options)), payload)))),
    "history.cherryPick": (payload, options) =>
      guard("history.cherryPick", withMeta(options, (m) => registry.history(payload.projectId, "cherryPick", payload, m))),
    "history.revert": (payload, options) =>
      guard("history.revert", withMeta(options, (m) => registry.history(payload.projectId, "revert", payload, m))),
    "history.log": ({ projectId, branch, before, limit }) => guard("history.log", registry.historyLog(projectId, branch, before, limit)),
  });
};

// The `diagnostics.*` handlers (contracts' `rpc/diagnostics.ts`) as a handler module over the
// server's one context (#230): status, export, purge, a project's collection, consent and records.
import { Effect } from "effect";
import { metaJson } from "./history.ts";
import { askerOf } from "./plugins/rpc.ts";
import { type HandlerCtx, handlersOf } from "./handler-ctx.ts";

/** The audit's word for a purge selector (never the project id or the date). */
const purgeReason = (selector: unknown): string =>
  selector === "all" ? "all" : selector !== null && typeof selector === "object" && "before" in selector ? "before" : "project";

/** This feature's `FinRpcs` handlers over the server's one context (#230; listed in `generated/handlers-index.ts`). */
export const rpcHandlers = (ctx: HandlerCtx) => {
  const { registry, diagnostics, connections, principalOf, guard, withCredential, auditAs } = ctx;
  return handlersOf({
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
        withCredential(options, (meta) => registry.on<{ projectId: string; collect: "default" | "never" }>(projectId, (engine) => engine.setCollect(collect, metaJson(meta)))),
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

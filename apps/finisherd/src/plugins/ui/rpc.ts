// The plugin UI handler module (plan 8K Task 7): `plugin.ui.contributions` over the installed
// plugins (`contributions.ts`), the project's offer (8I's enablement, `customise/offered.ts`) and
// what the asking connection's client renders (its hello's `ui`, `connections.ts`).
import type { ClientUi as ClientUiWire, FinError } from "@finisher/contracts";
import { UI_TABLES } from "@finisher/contracts/ui-tables";
import type { PluginUiContributions } from "@finisher/core-types";
import { pluginHostFeatures } from "@finisher/fin-node";
import { Effect } from "effect";
import { chainOf } from "../../chain/chain.ts";
import type { HandlerCtx } from "../../handler-ctx.ts";
import { type ClientUi, consoleUi, makeUiContributions, servedUiKinds, storedUi, type UiContributionsService } from "./contributions.ts";

export interface ContributionsHandlerDeps {
  readonly guard: <A>(tag: string, self: Effect.Effect<A, FinError>) => Effect.Effect<A, FinError>;
  readonly service: UiContributionsService;
  /** The project's offer (none wired: every plugin is offered), its file read from `dir`. */
  readonly offered?: (projectId: string, dir: string | undefined) => Effect.Effect<(pluginId: string) => boolean, FinError>;
  /** What the call's connection renders (`undefined`: its hello named none). */
  readonly clientOf: (options: object) => ClientUiWire | undefined;
  /** The console's set, for a client that named none. */
  readonly console: ClientUi;
  /** The project's folder the chain captured (`projectReach`). */
  readonly authorizedDir: (options: object, projectId: string) => string | undefined;
}

export function contributionsHandlers(d: ContributionsHandlerDeps) {
  return {
    "plugin.ui.contributions": ({ projectId }: { readonly projectId: string; readonly branch?: string }, options: object): Effect.Effect<PluginUiContributions, FinError> =>
      d.guard(
        "plugin.ui.contributions",
        Effect.suspend(() => {
          const client = d.clientOf(options) ?? d.console;
          const offered = d.offered === undefined ? Effect.succeed(() => true) : d.offered(projectId, d.authorizedDir(options, projectId));
          return Effect.flatMap(offered, (o) => d.service.forProject(projectId, o, client));
        }),
      ),
  };
}

/** This feature's `FinRpcs` handlers over the server's one context (listed in `generated/handlers-index.ts`). */
export const rpcHandlers = (ctx: HandlerCtx) => {
  const serverData = ctx.admin.control.serverData;
  const tables = ctx.plugins.tables;
  const served = servedUiKinds(pluginHostFeatures());
  const service = makeUiContributions({
    rows: () => tables.installed().flatMap((r) => tables.installedFull(r.id) ?? []),
    looped: (id, projectId) => tables.crashLoops.looped(id, projectId),
    // A server without a data folder has no store: nothing is installed to read.
    readUi: serverData === undefined ? async () => undefined : storedUi(serverData),
    served,
  });
  const e = ctx.customise?.enablement;
  return contributionsHandlers({
    guard: ctx.guard,
    service,
    ...(e === undefined ? {} : { offered: (projectId: string, dir: string | undefined) => Effect.map(e.offer(projectId, { captured: dir }), (o) => o.offered) }),
    clientOf: (options) => {
      const id = (options as { readonly client?: { readonly id: number } }).client?.id;
      return id === undefined ? undefined : ctx.connections.get(id)?.ui;
    },
    console: consoleUi(served, UI_TABLES.gestures),
    authorizedDir: (options, projectId) => chainOf(options)?.facts.projectDirs?.[projectId],
  });
};

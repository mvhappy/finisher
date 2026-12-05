// The plugin UI handler module (plan 8K Task 7): `plugin.ui.contributions` over the installed
// plugins (`contributions.ts`), the project's offer (8I's enablement, `customise/offered.ts`) and
// what the asking connection's client renders (its hello's `ui`, `connections.ts`). Only people
// read it (`RULE_WHO.people`: the console and paired devices): `fin` and agents get no UI surface
// (fc §5.10 U5, D16), which keeps plugin-authored UI text out of models (§6.3); they reach the same
// effects through the commands and ops the surfaces end in. The rule says so (`only: "people"`,
// arch D53: the chain answers anyone else `SCOPE_DENIED {reason: principalKind}`), and the handler
// checks it again with the same answer, so a path around the chain is refused too.
// `plugin.ui.render` (8K Task 8, `render.ts`) is people-only the same way: a surface's state
// document under the viewer's own authority, each render job journaled as `plugin.ui`; with
// `reveal` it opens a reveal, checked again first (8K Task 9, `notices.ts`). The reveal and the
// UI stream are `calls-rpc.ts`'. One UI service per server (`service.ts`), whose host calls the
// plugin host serves (`PluginHost.ui`).
import { type ClientUi as ClientUiWire, type FinError, type Principal, RULE_WHO } from "@finisher/contracts";
import { UI_TABLES } from "@finisher/contracts/ui-tables";
import type { PluginUiContributions, PluginUiRenderRequest, PluginUiRenderResult } from "@finisher/core-types";
import { pluginHostFeatures } from "@finisher/fin-node";
import { Effect } from "effect";
import { chainOf } from "../../chain/chain.ts";
import { wrongKind } from "../../chain/fixes.ts";
import { finError } from "../../errors.ts";
import { ANONYMOUS } from "../../principal.ts";
import type { HandlerCtx } from "../../handler-ctx.ts";
import { type ClientUi, consoleUi, makeUiContributions, servedUiKinds, storedUi, type UiContributionsService } from "./contributions.ts";
import { uiCallHandlers, type UiCallHandlerDeps } from "./calls-rpc.ts";
import type { UiRenderEvent } from "./render.ts";
import { makeUiEdits } from "./edit-record.ts";
import { makeUiService, type UiService } from "./service.ts";

export interface ContributionsHandlerDeps {
  readonly guard: <A>(tag: string, self: Effect.Effect<A, FinError>) => Effect.Effect<A, FinError>;
  readonly service: UiContributionsService;
  readonly principalOf: (options: object) => Principal | undefined;
  /** The project's offer (none wired: every plugin is offered), its file read from `dir`. */
  readonly offered?: (projectId: string, dir: string | undefined) => Effect.Effect<(pluginId: string) => boolean, FinError>;
  /** What the call's connection renders (`undefined`: its hello named none). */
  readonly clientOf: (options: object) => ClientUiWire | undefined;
  /** The console's set, for a client that named none. */
  readonly console: ClientUi;
  /** The project's folder the chain captured (`projectReach`). */
  readonly authorizedDir: (options: object, projectId: string) => string | undefined;
}

/** People only, the chain's answer for anyone else (module docs). */
const asPerson = <A>(tag: string, d: Pick<ContributionsHandlerDeps, "principalOf">, options: object, use: (p: Principal) => Effect.Effect<A, FinError>): Effect.Effect<A, FinError> => {
  const p = d.principalOf(options);
  return p === undefined || !RULE_WHO.people.test(p) ? Effect.fail(wrongKind(tag, p ?? ANONYMOUS, "people")) : use(p);
};

export interface RenderHandlerDeps extends Pick<ContributionsHandlerDeps, "guard" | "principalOf"> {
  /** `undefined`: this server runs no plugins (`PLUGIN_RUNTIME_UNAVAILABLE`). */
  readonly service: UiService | undefined;
  /** The open of a reveal and a person's own render, with their actions' references (`calls-rpc.ts`). */
  readonly openReveal: ReturnType<typeof uiCallHandlers>["openReveal"];
  readonly renderOwn: ReturnType<typeof uiCallHandlers>["renderOwn"];
}

export function renderHandlers(d: RenderHandlerDeps) {
  return {
    "plugin.ui.render": (payload: unknown, options: object): Effect.Effect<PluginUiRenderResult, FinError> =>
      d.guard(
        "plugin.ui.render",
        Effect.suspend(() =>
          asPerson("plugin.ui.render", d, options, (p) =>
            d.service === undefined
              ? Effect.fail(finError("PLUGIN_RUNTIME_UNAVAILABLE", "this server does not run plugins", {}))
              : (payload as PluginUiRenderRequest).reveal != null
                ? d.openReveal(p, payload as PluginUiRenderRequest & { reveal: string }, options)
                : d.renderOwn(p, payload as PluginUiRenderRequest, options),
          ),
        ),
      ),
  };
}

/** A render event as the journal's `plugin.ui` v1 row: the surface (the journal hashes it), the outcome, never the state. */
export function journalUiRender(journal: { recordPlugin(kind: "plugin.ui", kv: number, pluginId: string, payloadJson: string): void }, e: UiRenderEvent): void {
  try {
    journal.recordPlugin("plugin.ui", 1, e.plugin, JSON.stringify({ surface: e.surface, outcome: e.outcome, ...(e.code === undefined ? {} : { code: e.code }), micros: e.micros }));
  } catch (err) {
    process.stderr.write(`finisherd: warning: the journal refused a plugin.ui row: ${String((err as { code?: unknown }).code ?? err)}\n`);
  }
}

/** One UI service per server (its states, its pace, its subscribers), however many transports serve it. */
const services = new WeakMap<object, UiService>();

/** The render, reveal and stream handlers over one UI service (`rpcHandlers`; tests). */
export function uiHandlers(d: UiCallHandlerDeps) {
  const calls = uiCallHandlers(d);
  const { openReveal, renderOwn, ...rpcs } = calls;
  return { ...renderHandlers({ guard: d.guard, principalOf: d.principalOf, service: d.service, openReveal, renderOwn }), ...rpcs };
}

export function contributionsHandlers(d: ContributionsHandlerDeps) {
  return {
    "plugin.ui.contributions": ({ projectId }: { readonly projectId: string }, options: object): Effect.Effect<PluginUiContributions, FinError> =>
      d.guard(
        "plugin.ui.contributions",
        Effect.suspend(() =>
          asPerson("plugin.ui.contributions", d, options, () => {
            const client = d.clientOf(options) ?? d.console;
            const offered = d.offered === undefined ? Effect.succeed(() => true) : d.offered(projectId, d.authorizedDir(options, projectId));
            return Effect.flatMap(offered, (o) => d.service.forProject(projectId, o, client));
          }),
        ),
      ),
  };
}

/**
 * The server's one UI service (module docs), made on first ask for any of the UI handler modules
 * (`rpcHandlers` here, `act-rpc.ts`): `undefined` when the server runs no plugins or has no data folder.
 */
export function uiServiceOf(ctx: HandlerCtx): UiService | undefined {
  const serverData = ctx.admin.control.serverData;
  const commands = ctx.pluginCommands;
  if (commands === undefined || serverData === undefined) return undefined;
  const had = services.get(commands);
  if (had !== undefined) return had;
  const tables = ctx.plugins.tables;
  const e = ctx.customise?.enablement;
  const journal = ctx.diagnostics.journal;
  const host = commands.host;
  const ui = makeUiService({
    host,
    engine: commands.engine,
    // A project is known when it is open, or its folder is indexed (a reveal names no other).
    projects: {
      known: (id) => ctx.registry.isOpen(id) || ctx.registry.indexedDirOf(id) !== undefined,
      resolveBranch: (id, branch) => ctx.registry.resolveBranch(id, branch),
      snapshot: (id, branch) => ctx.registry.snapshot(id, branch),
    },
    installed: (id) => tables.installedFull(id),
    grantRows: (id) => tables.grants(id),
    reach: () => host.reach(),
    sessionOf: (p) => ctx.agents.store.get(p.id),
    readUi: storedUi(serverData),
    documents: commands.host.uiDocuments,
    log: (m) => void process.stderr.write(`finisherd: warning: ${m}\n`),
    onRender: (ev) => journalUiRender(journal, ev),
    // The open project's offer (its rule opened it), as a command run asks it.
    ...(e === undefined ? {} : { offer: (projectId: string, pluginId: string) => e.check(projectId, pluginId, "open") }),
    // An agent's job's reveal meets the command rules, as `plugin.ui.reveal` does.
    rules: { check: ctx.commandPolicy, projects: ctx.projects },
    // Surface writes (8K Task 10): the surfaces-edit records and the command registry.
    writes: { edits: makeUiEdits(tables.store), resolve: (p, name) => commands.registry.resolve(p, name) },
  });
  services.set(commands, ui);
  // The plugin host serves `ui.state.set`, `ui.notify` and `ui.reveal` through it.
  host.ui = ui.hostCalls;
  return ui;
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
  const ui = uiServiceOf(ctx);
  const rendered = uiHandlers({ guard: ctx.guard, principalOf: (options) => chainOf(options)?.principal, service: ui, connections: ctx.connections });
  const contributions = contributionsHandlers({
    guard: ctx.guard,
    service,
    principalOf: (options) => chainOf(options)?.principal,
    ...(e === undefined ? {} : { offered: (projectId: string, dir: string | undefined) => Effect.map(e.offer(projectId, { captured: dir }), (o) => o.offered) }),
    clientOf: (options) => {
      const id = (options as { readonly client?: { readonly id: number } }).client?.id;
      return id === undefined ? undefined : ctx.connections.get(id)?.ui;
    },
    console: consoleUi(served, UI_TABLES.gestures),
    authorizedDir: (options, projectId) => chainOf(options)?.facts.projectDirs?.[projectId],
  });
  return { ...contributions, ...rendered };
};

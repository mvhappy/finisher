// The RPC handlers of plugin commands (sp8b Task 9): `plugin.commands` and `plugin.command.run`,
// served once the plugin host runs (`PluginCommandsTag`; without it both answer
// `PLUGIN_RUNTIME_UNAVAILABLE`). The commit goes through the chain's `tx.commit` (`commitVia`).
// With a project (8I Task 11a), the list holds only the plugins that project offers and a run of
// one it does not answers `PLUGIN_NOT_ENABLED_FOR_PROJECT {by}` (`customise/offered.ts`).
import { actsForAgent, type FinError, isAgentSession, type Principal, type Session } from "@finisher/contracts";
import type { Cursor } from "../../agent/read-cursors.ts";
import type { PluginCommandRunRequest } from "@finisher/core-types";
import { Context, Effect } from "effect";
import { chainOf, spendGrant } from "../../chain/chain.ts";
import { authorizationIn } from "../../agent/egress-authorization.ts";
import { authorOf, stampedAuthor } from "../../chain/policy.ts";
import { finError } from "../../errors.ts";
import type { JobEngine } from "../../jobs/api.ts";
import type { ProjectRegistryShape } from "../../projects.ts";
import { callerOf, type CommandDataDeps, commandDataOf } from "./command-data.ts";
import { type CommandRunEvent, type CommitAsInvoker, makeCommandRun } from "./command-run.ts";
import { type CommandRegistry, commandsDigest, makeCommandRegistry } from "./commands.ts";
import { type Offered, offeredCommands } from "../offer-filter.ts";
import type { KindSpec } from "../../jobs/kinds.ts";
import { pluginCommandKind } from "../../jobs/kinds/plugin.command.ts";
import type { PluginTables } from "../tables.ts";
import { withHostCommit } from "./commit-channel.ts";
import type { PluginHost } from "./processes.ts";
import { sessionReach } from "./rights.ts";
import type { HandlerCtx } from "../../handler-ctx.ts";
import type { Enablement } from "../../customise/offered.ts";

export interface PluginCommandsService {
  readonly registry: CommandRegistry;
  readonly host: Pick<PluginHost, "rightsOf" | "calls" | "reach" | "rootsOf" | "stageReach" | "uiDocuments" | "ui">;
  readonly engine: Pick<JobEngine, "submit" | "wait" | "cancel" | "get">;
  /** The journal's `plugin.command` (Task 15). */
  readonly onRun?: (e: CommandRunEvent) => void;
  /** Enabled, active code plugins: `server.status`'s `PLUGINS_UNCONFINED {enabled}` (Decision 17). */
  readonly enabledCode?: () => number;
}

export class PluginCommandsTag extends Context.Service<PluginCommandsTag, PluginCommandsService>()("finisherd/PluginCommands") {}

type Handler = (payload: unknown, options: object) => Effect.Effect<unknown, FinError>;

export interface CommandHandlerDeps {
  readonly service: PluginCommandsService | undefined;
  readonly projects: Pick<ProjectRegistryShape, "resolveBranch" | "snapshot">;
  /** The chained handlers (`withChain`'s result), read when a run commits. */
  readonly chained: () => Record<string, Handler>;
  /** An `agent` principal's session: its rights' branch reach (`sessionReach`, Gitea #21). */
  readonly sessionOf?: (p: Principal) => Session | undefined;
  readonly authorOf?: (p: Principal) => string | undefined;
  /** The read cursors (arch D41): an `agent` or `mcp` invoker's is pinned when its command is invoked. */
  readonly cursorOf?: (author: string, projectId: string, branch: string) => Cursor | undefined;
  readonly guard: <A>(tag: string, self: Effect.Effect<A, FinError>) => Effect.Effect<A, FinError>;
  /** What an agent caller's `data` is scrubbed with and spilled to (8J Task 3, `command-data.ts`). */
  readonly data?: CommandDataDeps;
  /** What a project offers (8I Task 11a, `customise/offered.ts`); absent: nothing is narrowed. */
  readonly offer?: {
    /** Whether `projectId` (none: the server, `managed` alone) offers each plugin, its project file read from `dir` (the captured folder). */
    readonly offered: (projectId: string | undefined, dir: string | undefined) => Effect.Effect<Offered, FinError>;
    readonly check: (projectId: string, pluginId: string) => Effect.Effect<void, FinError>;
  };
  /** The project's folder the chain captured for the call (`RuleFacts.projectDirs`). */
  readonly authorizedDir?: (options: object, projectId: string) => string | undefined;
}

const unavailable = (): FinError => finError("PLUGIN_RUNTIME_UNAVAILABLE", "this server does not run plugin commands", {});

export function commandHandlers(d: CommandHandlerDeps) {
  const principalOf = (options: object): Principal | undefined => chainOf(options)?.principal;
  const runner = (options: object) => {
    const s = d.service;
    if (s === undefined) return undefined;
    // The invoker's own `tx.commit`, on its own connection, through every stage of the chain.
    const commit: CommitAsInvoker = (projectId, tx, generation, opts) =>
      Effect.suspend(() => {
        const h = d.chained()["tx.commit"];
        if (h === undefined) return Effect.fail(finError("INTERNAL", "tx.commit is not served", {}));
        return h({ projectId, tx, ...(generation === undefined ? {} : { generation }) }, withHostCommit(options, opts)) as Effect.Effect<never, FinError>;
      });
    return makeCommandRun({
      registry: s.registry,
      host: s.host,
      engine: s.engine,
      projects: d.projects,
      commit,
      ...(d.sessionOf === undefined ? {} : { sessionRootOf: (p: Principal) => (isAgentSession(p) ? sessionReach(d.sessionOf?.(p)) : undefined) }),
      authorOf: (p) => stampedAuthor(p, d) ?? authorOf(p),
      seenOf: (p, projectId, branch) => {
        const author = actsForAgent(p) && d.cursorOf !== undefined ? stampedAuthor(p, d) : undefined;
        return author === undefined ? undefined : { branch, cursor: d.cursorOf!(author, projectId, branch) };
      },
      ...(s.onRun === undefined ? {} : { onRun: s.onRun }),
      ...(d.data === undefined ? {} : { data: d.data }),
      ...(d.offer === undefined ? {} : { offer: d.offer.check }),
    });
  };
  return {
    "plugin.commands": ({ projectId }: { readonly projectId?: string }, options: object) =>
      d.guard(
        "plugin.commands",
        Effect.suspend(() => {
          const p = principalOf(options);
          if (d.service === undefined || p === undefined) return Effect.fail(unavailable());
          const all = d.service.registry.list(p);
          // A project's list (8I Task 11a): only the plugins it offers, with that list's digest;
          // without a project, those `managed` does not forbid (Task 11b).
          const offer = d.offer;
          if (offer === undefined) return all;
          return Effect.flatMap(offer.offered(projectId, projectId === undefined ? undefined : d.authorizedDir?.(options, projectId)), (offered) => Effect.map(all, (list) => offeredCommands(list, offered, commandsDigest)));
        }),
      ),
    "plugin.command.run": (req: PluginCommandRunRequest, options: object) =>
      d.guard(
        "plugin.command.run",
        Effect.suspend(() => {
          const p = principalOf(options);
          const r = runner(options);
          if (r === undefined || p === undefined) return Effect.fail(unavailable());
          // The plugin the command rules decided on, and the chain's spend of the run's grant (8J Task 4 review).
          const authorization = authorizationIn(options);
          return r.run(p, req, callerOf(options), { ...(authorization === undefined ? {} : { authorization }), spend: () => spendGrant(options) });
        }),
      ),
    /** The run of a call's connection (its commit as that connection's principal): a surface write's (8K Task 10, `ui/act-rpc.ts`). */
    runner,
  };
}

/** The server's plugin commands: the registry, the `plugin.command` kind and, once the engine runs, the service. */
export function serverPluginCommands(d: { readonly serverData: string; readonly tables: PluginTables; readonly host: PluginHost }) {
  const registry = makeCommandRegistry({ serverData: d.serverData, tables: d.tables });
  return {
    registry,
    kind: pluginCommandKind({ contextOf: (job, o) => d.host.contextOf(job, o), timeoutOf: registry.timeoutOf }) as unknown as KindSpec,
    // Every run, refusals included, is journaled as `plugin.command` (Task 15).
    service: (engine: PluginCommandsService["engine"]): PluginCommandsService => ({
      registry, host: d.host, engine, onRun: (e) => d.host.onCommandRun(e),
      enabledCode: () => d.tables.installed().filter((r) => r.kind === "code" && r.enabled && r.state === "active").length,
    }),
  };
}

/** The offer as the command handlers ask it, for the `commands` kind (Task 11c): the list from the captured folder (`projectReach`), a run from the open one (`project`). */
function offerOf(e: Enablement): NonNullable<CommandHandlerDeps["offer"]> {
  return {
    offered: (projectId, dir) => Effect.map(e.offer(projectId, { captured: dir }), (o) => (id: string) => o.offeredKind(id, "commands")),
    check: (projectId, pluginId) => e.check(projectId, pluginId, "open", "commands"),
  };
}

/** The command handlers' deps over the server's one context. */
const depsOf = (ctx: HandlerCtx): CommandHandlerDeps => ({
  service: ctx.pluginCommands,
  projects: ctx.registry,
  chained: () => ctx.chained.current,
  sessionOf: (p) => ctx.agents.store.get(p.id),
  authorOf: (p) => ctx.hooks.authorOf?.(p),
  cursorOf: (a, p, b) => ctx.agents.store.cursors.get(a, p, b), // arch D41: an agent's command commits under the cursor read at invoke
  guard: ctx.guard,
  data: commandDataOf(ctx),
  ...(ctx.customise === undefined ? {} : { offer: offerOf(ctx.customise.enablement) }),
  authorizedDir: (options, projectId) => chainOf(options)?.facts.projectDirs?.[projectId],
});

/** The command run of a call's connection, as `plugin.command.run` runs it (8K Task 10's surface writes). */
export const commandRunnerOf = (ctx: HandlerCtx) => commandHandlers(depsOf(ctx)).runner;

/** This feature's `FinRpcs` handlers over the server's one context (#230; listed in `generated/handlers-index.ts`). */
export const rpcHandlers = (ctx: HandlerCtx) => {
  const commands = commandHandlers(depsOf(ctx));
  return {
    "plugin.commands": (payload: object, options: object) => commands["plugin.commands"](payload, options),
    "plugin.command.run": (payload: unknown, options: object) => commands["plugin.command.run"](payload as PluginCommandRunRequest, options),
  };
};

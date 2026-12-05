// A real plugin command path for tests (sp8b Task 9): one installed, enabled code plugin under
// the real plugin host, job engine, project registry and middleware chain, with the chain's own
// `tx.commit` and the `plugin.commands`/`plugin.command.run` handlers on one connection. Used by
// `plugins-commands.test.ts` (the probe) and `plugins-sdk-e2e.test.ts` (the SDK examples).
import { mkdirSync, mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, Principal, Session } from "@finisher/contracts";
import type { CommittedTx, PluginCommandRunResult } from "@finisher/core-types";
import { Effect, Exit, type Fiber, Layer, Scope } from "effect";
import { chainOf, withChain, writeGuardOf } from "../../src/chain/chain.ts";
import { withoutVia } from "../../src/chain/client-via.ts";
import { type AgentOrigin, Connections } from "../../src/connections.ts";
import { type ControlStore, ControlStoreTag, openControlStore } from "../../src/control/db.ts";
import { agentJobPolicy } from "../../src/agent/job-policy.ts";
import type { PolicyRule } from "../../src/chain/policy.ts";
import { actorFor } from "../../src/diagnostics.ts";
import type { JobEngine } from "../../src/jobs/engine.ts";
import { JobEventSinkTag, memorySink } from "../../src/jobs/events.ts";
import { pluginCommandKind } from "../../src/jobs/kinds/plugin.command.ts";
import { buildJobEngine } from "../../src/jobs/layer.ts";
import { chainJobs } from "../../src/jobs/rpc.ts";
import type { ReadCursors } from "../../src/agent/read-cursors.ts";
import { seedFirstWrite } from "../../src/branch-seen.ts";
import { commandHandlers, type PluginCommandsService } from "../../src/plugins/host/command-rpc.ts";
import type { CommandRunEvent } from "../../src/plugins/host/command-run.ts";
import { makeCommandRegistry } from "../../src/plugins/host/commands.ts";
import { txToCommit } from "../../src/plugins/host/commit-channel.ts";
import type { EgressTestHooks } from "../../src/plugins/host/egress.ts";
import { makePluginHost, type PluginHost } from "../../src/plugins/host/processes.ts";
import { PluginTables } from "../../src/plugins/tables.ts";
import { LOCAL } from "../../src/principal.ts";
import { makeProjectRegistry, type ProjectRegistryShape } from "../../src/projects.ts";
import { run } from "./jobs.ts";

type Handler = (payload: unknown, options: object) => Effect.Effect<unknown, FinError>;

export interface CommandRigOptions {
  /** `@publisher/name`. */
  readonly id: string;
  readonly version?: string;
  /** Fills the plugin's store folder (`plugins/store/<id>/<version>-t`), which exists empty. */
  readonly place: (dir: string) => void;
  /** The granted permissions (as the console would record them). */
  readonly grants: ReadonlyArray<object>;
  /** Transactions committed to the new project before the test (`tx(...)` shapes). */
  /** Each gets the bindings of the earlier ones (`$a` → `a1_<tag>`: minted ids carry a device tag). */
  readonly setup: ReadonlyArray<(rev: number, ids: Readonly<Record<string, string>>) => Record<string, unknown>>;
  readonly egressHooks?: EgressTestHooks;
  /**
   * The branch ids the project's review policy protects (5E). Default none, so a credential's
   * command may commit to `main`; without a reviews store the chain would protect `main`.
   */
  readonly protectedBranches?: ReadonlyArray<string>;
  /** Runs when the test ends (the caller's `afterEach` list). */
  readonly cleanups: Array<() => Promise<void> | void>;
  /** Read cursors (arch D41): the chain stamps from them and the host pins them, as `handlers.ts` wires them. */
  readonly cursors?: ReadCursors;
  /** The agent sessions by id (8J Task 3: a spill's workspace is its session's, in the rig's project). */
  readonly sessions?: (id: string) => { readonly id: string } | undefined;
  /** The chain's stage-5 policies over the rig's control store (8J Task 4 review: the production command rules). */
  readonly policies?: (control: ControlStore) => ReadonlyArray<PolicyRule>;
  /** Installs the server's job admission (`agentJobPolicy`, with the egress check) on the rig's engine. */
  readonly admission?: boolean;
  /** The plugin's install source and "agents may call this plugin unasked" record (default registry, unset). */
  readonly source?: "registry" | "dev" | "bundled";
  readonly agentsUnasked?: boolean;
  /** More connections by client id, each with its principal (8K Task 10: people on several connections); 1 is the rig's own. */
  readonly clients?: Readonly<Record<number, Principal>>;
  /** More handlers behind the same chain (8K Task 10's UI writes), given the rig's parts. */
  readonly extra?: (x: RigParts) => Record<string, Handler>;
}

/** What `extra` builds its handlers from. */
export interface RigParts {
  /** The command run of a call's connection, as `plugin.command.run` runs it. */
  readonly runner: ReturnType<typeof commandHandlers>["runner"];
  readonly connections: Connections;
  readonly registry: ReturnType<typeof makeCommandRegistry>;
  readonly host: PluginHost;
  readonly engine: JobEngine;
  readonly tables: PluginTables;
  readonly projects: ProjectRegistryShape;
  readonly control: ControlStore;
  readonly serverData: string;
  readonly projectId: string;
}

export interface CommandRig {
  readonly serverData: string;
  readonly control: ControlStore;
  readonly engine: JobEngine;
  readonly host: PluginHost;
  readonly tables: PluginTables;
  readonly projects: ProjectRegistryShape;
  readonly projectId: string;
  /** The setup commits' bindings by placeholder (`$a` → the asset's whole id). */
  readonly ids: Readonly<Record<string, string>>;
  readonly runs: CommandRunEvent[];
  /** Every `tx.commit` that reached the handler: the payload and the chain's options. */
  readonly commits: Array<{ readonly payload: { readonly tx: Record<string, unknown> }; readonly options: Record<string, unknown> }>;
  /** Binds `p` to the rig's connection (the live invoker the chain reads). */
  as(p: Principal): void;
  /** `tag` through the chain on connection `client` (default 1). */
  call<A>(tag: string, payload: unknown, client?: number): Promise<Exit.Exit<A, FinError>>;
  readonly connections: Connections;
  /** `call`, as a fiber the test can interrupt (the caller going away). */
  fork(tag: string, payload: unknown): Fiber.Fiber<unknown, FinError>;
  /** `plugin.command.run` of the plugin's `command` with `args`. */
  run(command: string, args: unknown, more?: Record<string, unknown>): Promise<Exit.Exit<PluginCommandRunResult, FinError>>;
  head(): Promise<number>;
  commit(t: Record<string, unknown>): Promise<CommittedTx>;
  /** Where the connection's requests come from (`agentOriginOf`); `undefined`: no agent's process. */
  origin(o: AgentOrigin | undefined): void;
}

export async function commandRig(opts: CommandRigOptions): Promise<CommandRig> {
  const version = opts.version ?? "1.0.0";
  const serverData = realpathSync(mkdtempSync(join(tmpdir(), "fin-plugin-cmds-")));
  const control = openControlStore(serverData, { serverId: "sid-test", checkpoint: false });
  const tables = new PluginTables(control);
  const host = makePluginHost({ serverData, control, tables, log: () => {}, ...(opts.egressHooks === undefined ? {} : { egressHooks: opts.egressHooks }) });
  const registry = makeCommandRegistry({ serverData, tables });
  const sink = memorySink();
  const engine = await Effect.runPromise(
    buildJobEngine(serverData, {
      testKinds: false,
      cgroups: "off",
      cores: 4,
      timing: { killWaitMs: 2000, exitDrainMs: 100, hungMs: 1500 },
      register: (r) => {
        host.register(r);
        r.registerKind(pluginCommandKind({ contextOf: (j, o) => host.contextOf(j, o), timeoutOf: registry.timeoutOf }) as never);
      },
    }).pipe(Effect.provide(Layer.mergeAll(Layer.succeed(ControlStoreTag, control), Layer.succeed(JobEventSinkTag, sink)))),
  );
  host.bind(engine);
  if (opts.admission === true) engine.admit(agentJobPolicy({ get: () => undefined }));
  const scope = Effect.runSync(Scope.make());
  const projects = await Effect.runPromise(Scope.provide(scope)(makeProjectRegistry(join(serverData, "registry"))));
  opts.cleanups.push(async () => {
    await Effect.runPromise(host.close());
    await run(engine.close());
    await Effect.runPromise(Scope.close(scope, Exit.void));
    await control.close();
    rmSync(serverData, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  });
  // The plugin as an installed, enabled code plugin.
  const dir = `store/${opts.id}/${version}-t`;
  const full = join(serverData, "plugins", ...dir.split("/"));
  mkdirSync(full, { recursive: true });
  opts.place(full);
  tables.addPlugin({ id: opts.id, version, source: opts.source ?? "registry", treeHash: "t", dir, kind: "code", enabled: true, state: "active", ...(opts.agentsUnasked === undefined ? {} : { agentsUnasked: opts.agentsUnasked }), installedBy: "console:console", installedAt: 0 });
  tables.setGrants(opts.id, version, opts.grants.map((g) => JSON.stringify(g)), "console:console", 0);

  const { projectId } = await Effect.runPromise(projects.create(join(serverData, "p"), "Commands", "30"));
  const ids: Record<string, string> = {};
  for (const [rev, make] of opts.setup.entries()) Object.assign(ids, ((await Effect.runPromise(projects.commit(projectId, make(rev, ids)))) as CommittedTx).bindings);

  // The chain over the real `tx.commit` (as `handlers.ts` serves it) and the command handlers.
  const connections = new Connections("socket", () => "/sd/run/fin.sock");
  connections.attach(1, { close() {}, closeAfterReply() {}, terminate() {} });
  connections.get(1)!.principal = LOCAL;
  for (const [id, p] of Object.entries(opts.clients ?? {})) {
    connections.attach(Number(id), { close() {}, closeAfterReply() {}, terminate() {} });
    connections.get(Number(id))!.principal = p;
  }
  let origin: AgentOrigin | undefined;
  connections.get(1)!.peer = { pid: 4242 };
  connections.useLineage({ match: () => (origin === undefined ? undefined : "session" in origin ? { session: origin.session, pid: 4242, start: "s" } : origin), lives: () => false });
  let liveInvoker: Principal | undefined = LOCAL;
  host.serve({
    live: (o) =>
      liveInvoker !== undefined && o.kind === liveInvoker.kind && o.id === liveInvoker.id
        ? liveInvoker
        : Object.values(opts.clients ?? {}).find((p) => p.kind === o.kind && p.id === o.id),
    reach: { subtree: (_p, _root, _project, branch) => Effect.succeed(branch) },
    snapshot: (id, branch) => projects.snapshot(id, branch),
  });
  const runs: CommandRunEvent[] = [];
  const service: PluginCommandsService = { registry, host, engine, onRun: (e) => void runs.push(e) };
  let chained: Record<string, Handler> = {};
  const cursors = opts.cursors;
  const sessionById = (id: string) => (opts.sessions?.(id) === undefined ? undefined : { id, projectId });
  const data = { rootsOf: (p: string | undefined) => host.rootsOf(p), dirOf: (p: string) => projects.dirOf(p), sessionById };
  // An agent session's reach is its root branch (`sessionReach`): the rig's sessions are rooted at `main`.
  const mainId = await Effect.runPromise(projects.resolveBranch(projectId, "main"));
  const sessionOf = (p: Principal) => (p.kind === "agent" && sessionById(p.id) !== undefined ? ({ id: p.id, projectId, mode: "draft", rootBranch: mainId } as unknown as Session) : undefined);
  const commands = commandHandlers({ service, projects, data, sessionOf, chained: () => chained, guard: (_t, self) => self, ...(cursors === undefined ? {} : { cursorOf: (a: string, p: string, b: string) => cursors.get(a, p, b) }) });
  const commits: CommandRig["commits"] = [];
  const chainProjects = {
    isOpen: projects.isOpen,
    dirOf: projects.dirOf,
    indexedDirOf: projects.indexedDirOf,
    resolveBranch: projects.resolveBranch,
    branches: (id: string) => Effect.map(projects.branches(id, true), (r) => r.branches),
  };
  const handlers: Record<string, Handler> = {
    "tx.commit": (payload, options) => {
      const { projectId: p, tx: t, generation } = payload as { projectId: string; tx: unknown; generation?: never };
      const sent = txToCommit(t, options, withoutVia);
      commits.push({ payload: payload as never, options: options as Record<string, unknown> });
      const seed = (plan: boolean, c: unknown) => (cursors === undefined ? Effect.void : seedFirstWrite(cursors, options, plan, c as { seenThrough?: number }));
      // As `handlers.ts` (the real path: `plugins-commands-server.test.ts`): the host's dry run is planned by the store; the meta carries `seenGeneration`.
      return Effect.flatMap(writeGuardOf(options), (guard): Effect.Effect<unknown, FinError> =>
        "dryRun" in sent ? Effect.succeed(sent) : Effect.tap(projects.commit(p, sent.tx, generation, { ...actorFor(chainOf(options)!.principal, {}), guard, ...sent.meta }, undefined, sent.plan), (c) => seed(sent.plan, c)),
      );
    },
    "plugin.commands": commands["plugin.commands"] as Handler,
    "plugin.command.run": commands["plugin.command.run"] as Handler,
    ...opts.extra?.({ runner: commands.runner, connections, registry, host, engine, tables, projects, control, serverData, projectId }),
  };
  const seen = cursors === undefined ? {} : { seen: { cursorOf: (a: string, p: string, b: string) => cursors.get(a, p, b), resolveBranch: projects.resolveBranch } };
  chained = withChain(handlers, { connections, jobs: chainJobs(engine), projects: chainProjects, pluginCommands: { writes: registry.writes }, reviews: { item: () => undefined, protectedBranches: () => opts.protectedBranches ?? [] }, ...seen, ...(opts.policies === undefined ? {} : { policies: opts.policies(control) }) }) as unknown as Record<string, Handler>;
  const call = <A>(tag: string, payload: unknown, client = 1) => Effect.runPromiseExit(chained[tag]!(payload, { client: { id: client }, headers: {} }) as Effect.Effect<A, FinError>);
  return {
    serverData,
    control,
    engine,
    host,
    tables,
    projects,
    projectId,
    ids,
    runs,
    commits,
    connections,
    as(p) {
      liveInvoker = p;
      connections.get(1)!.principal = p;
    },
    call,
    fork: (tag, payload) => Effect.runFork(chained[tag]!(payload, { client: { id: 1 }, headers: {} })),
    run: (command, args, more = {}) => call<PluginCommandRunResult>("plugin.command.run", { projectId, name: `plugin:${opts.id}/${command}`, args, ...more }),
    head: async () => (await Effect.runPromise(projects.snapshot(projectId, "main"))).rev,
    commit: (t) => Effect.runPromise(projects.commit(projectId, t)),
    origin(o) {
      origin = o;
    },
  };
}

/** The value of a successful exit (a test failure naming the error otherwise). */
export const value = <A>(e: Exit.Exit<A, FinError>): A => {
  if (Exit.isSuccess(e)) return e.value;
  throw new Error(`expected success, got ${JSON.stringify(Exit.findErrorOption(e))}`);
};
/** The `FinError` of a failed exit. */
export const errorOf = (e: Exit.Exit<unknown, FinError>): FinError | undefined => (Exit.isSuccess(e) ? undefined : (Exit.findErrorOption(e) as { value?: FinError }).value);

// The plugin host's wiring in the server (sp8b Tasks 4, 5, 7, 9; out of `main.ts`, 8C Task 15):
// the plugin tables, developer mode's `@dev` row, the host with its roots, the plugin commands,
// the kinds the host registers with the engine, and what the transports serve. `main.ts` calls
// these in its own order: `pluginWiring` before the job engine, `register` with the engine's
// kinds, `bind` once it started, `watch` and `serve` once credentials, devices and sessions exist,
// `served` with the handlers' layers.
import { Effect, Layer } from "effect";
import type { Journal } from "@finisher/fin-node";
import type { Audit } from "../../control/audit.ts";
import type { ControlStore } from "../../control/db.ts";
import type { Credentials } from "../../auth/credentials.ts";
import type { JobEngine } from "../../jobs/api.ts";
import type { KindRegistry } from "../../jobs/kinds.ts";
import type { ProjectRegistryShape } from "../../projects.ts";
import { layerPlugins, type PluginsOptions } from "../registries.ts";
import { PluginTables } from "../tables.ts";
import { PluginCommandsTag, serverPluginCommands } from "./command-rpc.ts";
import { type ApprovedDevPlugin, devPluginForRun } from "./dev.ts";
import type { EgressTestHooks } from "./egress.ts";
import { makePluginHost } from "./processes.ts";
import type { RootDirs } from "../../media/roots.ts";
import { type rootsSignal, serverRootDirs } from "./roots.ts";
import { pluginCallDeps, type ServeSources } from "./serve.ts";

export interface PluginWiringDeps {
  /** Links resolved. */
  readonly serverData: string;
  readonly control: ControlStore;
  readonly credentials: Credentials;
  readonly audit: Audit;
  readonly journal: Pick<Journal, "enabled" | "training" | "recordPlugin">;
  readonly log: (level: "debug" | "warning", message: string) => void;
  readonly projects: Pick<ProjectRegistryShape, "dirOf" | "openDirs">;
  /** The media wiring's linked and pending folders (`media.rootDirs`). */
  readonly rootDirs: () => RootDirs;
  /** `rootsSignal()`, made before the project registry and media, which bump it (#697, #761). */
  readonly rootsChanged: ReturnType<typeof rootsSignal>;
  readonly dev?: ApprovedDevPlugin | undefined;
  readonly egress?: EgressTestHooks | undefined;
}

/** The plugin tables, host and commands of one server. */
export const pluginWiring = (d: PluginWiringDeps) =>
  Effect.gen(function* () {
    const tables = new PluginTables(d.control);
    // Developer mode: an earlier run's `@dev` row goes; this run's, if any, until it stops.
    yield* devPluginForRun(tables, d.dev, (m) => d.log("warning", m), d.audit);
    // Its texts and log lines lose the projects', libraries' and linked folders whole (#697).
    const roots = { dirOf: (id: string) => d.projects.dirOf(id), serverDirs: serverRootDirs(() => d.projects.openDirs(), d.rootDirs), onChange: d.rootsChanged.subscribe };
    const host = makePluginHost({ serverData: d.serverData, control: d.control, tables, credentials: d.credentials, roots, audit: d.audit, journal: d.journal, log: (l, m) => d.log(l === "warning" || l === "error" ? "warning" : "debug", m), ...(d.egress === undefined ? {} : { egressHooks: d.egress }) });
    const commands = serverPluginCommands({ serverData: d.serverData, tables, host });
    return {
      tables,
      host,
      commands,
      /** The `plugin` family and its kinds, before the engine starts (a restart reconciles jobs against them). */
      register(r: KindRegistry): void {
        host.register(r);
        r.registerKind(commands.kind);
      },
      /** The started engine: stops go to it, its job ends feed the crash loop. */
      bind: (engine: JobEngine): void => host.bind(engine),
      /** Plugin host calls (Task 7) read live invokers, session branch reach and snapshots. */
      serve: (s: ServeSources): void => host.serve(pluginCallDeps(s)),
      /** The plugin registries' service and the commands' RPC service (they need the control store, audit and fonts). */
      served: (engine: JobEngine, suggestions: NonNullable<PluginsOptions["suggestions"]>) =>
        Layer.mergeAll(layerPlugins(d.serverData, { host: host.hooks, suggestions }), Layer.succeed(PluginCommandsTag, commands.service(engine))),
    };
  });

export type PluginWiring = Effect.Success<ReturnType<typeof pluginWiring>>;

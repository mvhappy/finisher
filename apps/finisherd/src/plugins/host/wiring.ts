// The plugin host's wiring in the server (sp8b Tasks 4, 5, 7, 9; out of `server.ts`, 8C Task 15):
// the plugin tables, developer mode's `@dev` row, the host with its roots, the plugin commands,
// the kinds the host registers with the engine (8C's `plugin.analyze` and 8L's `plugin.file` among them), and what the transports serve. `server.ts` calls
// these in its own order: `pluginWiring` before the job engine, `register` with the engine's
// kinds, `bind` once it started, `watch` and `serve` once credentials, devices and sessions exist,
// `served` with the handlers' layers.
import { Effect, Layer } from "effect";
import { type Journal, Registry } from "@finisher/fin-node";
import type { AnalysesService } from "../../analysis/api.ts";
import { setAnalyzerSource } from "../../analysis/choose.ts";
import { wireAnalysisJournal } from "../../analysis/journal.ts";
import { chosenModels, readyModelDirs } from "../../analysis/models.ts";
import { analyzerSourceOf } from "../../analysis/run-wiring.ts";
import { withTestLanguages } from "../../analysis/test-hooks.ts";
import { locateOrt } from "../../analysis/ort.ts";
import type { Audit } from "../../control/audit.ts";
import type { ControlStore } from "../../control/db.ts";
import type { Credentials } from "../../auth/credentials.ts";
import type { JobEngine } from "../../jobs/api.ts";
import type { KindRegistry, KindSpec } from "../../jobs/kinds.ts";
import { analyzeKind, installedAnalyzers } from "../../jobs/kinds/analyze.ts";
import type { ProjectRegistryShape } from "../../projects.ts";
import { toFinError } from "../../errors.ts";
import { applyAdvisoriesAtStart } from "../advisories.ts";
import { PluginFilesTag, serverPluginFiles } from "../files/service.ts";
import { layerPlugins, type PluginsOptions } from "../registries.ts";
import { pluginRecordsOf } from "../agent-access.ts";
import { PluginTables } from "../tables.ts";
import { PluginCommandsTag, serverPluginCommands } from "./command-rpc.ts";
import { type ApprovedDevPlugin, devPluginForRun } from "./dev.ts";
import type { EgressTestHooks } from "./egress.ts";
import { makePluginHost } from "./processes.ts";
import type { RootDirs } from "../../media/roots.ts";
import { type rootsSignal, serverRootDirs } from "./roots.ts";
import { type AnalysisSources, pluginCallDeps, type ServeSources } from "./serve.ts";

export interface PluginWiringDeps {
  /** Links resolved. */
  readonly serverData: string;
  readonly control: ControlStore;
  readonly credentials: Credentials;
  readonly audit: Audit;
  readonly journal: Pick<Journal, "enabled" | "training" | "recordPlugin" | "recordAnalysis">;
  readonly log: (level: "debug" | "warning", message: string) => void;
  readonly projects: Pick<ProjectRegistryShape, "dirOf" | "openDirs" | "resolveBranch" | "snapshot" | "txGet">;
  /** The media wiring's start-up sweep of export commit temporaries (`exportsSwept`): a file export awaits it before its record changes. */
  readonly swept?: PromiseLike<unknown> | undefined;
  /** The analysis cache (8C Task 14): `plugin.analyze` commits into it. */
  readonly analyses: AnalysesService;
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
    // The signed disables a previous process committed and did not apply, applied before the job
    // engine (built after this) recovers and dispatches queued jobs (review, codex).
    const native = yield* Effect.try({ try: () => Registry.open(d.serverData), catch: toFinError });
    yield* Effect.catch(applyAdvisoriesAtStart({ native, tables, clock: Date.now, audit: d.audit }), (e) => Effect.logWarning(`finisherd: plugin advisories could not be applied at start: ${e.code}`));
    const egressRecords = pluginRecordsOf(tables);
    // Developer mode: an earlier run's `@dev` row goes; this run's, if any, until it stops.
    yield* devPluginForRun(tables, d.dev, (m) => d.log("warning", m), d.audit);
    // Its texts and log lines lose the projects', libraries' and linked folders whole (#697).
    const roots = { dirOf: (id: string) => d.projects.dirOf(id), serverDirs: serverRootDirs(() => d.projects.openDirs(), d.rootDirs), onChange: d.rootsChanged.subscribe };
    const host = makePluginHost({ serverData: d.serverData, control: d.control, tables, credentials: d.credentials, roots, audit: d.audit, journal: d.journal, log: (l, m) => d.log(l === "warning" || l === "error" ? "warning" : "debug", m), ...(d.egress === undefined ? {} : { egressHooks: d.egress }) });
    const commands = serverPluginCommands({ serverData: d.serverData, tables, host });
    // 8L Task 7-8: file commands run as cold `plugin.file` jobs, served by `plugin.file.run`, journaled as `plugin.file` v1.
    const files = serverPluginFiles({ serverData: d.serverData, tables, commands: commands.registry, host, projects: d.projects, swept: d.swept, journal: d.journal, log: d.log });
    return {
      tables,
      host,
      commands,
      /** The `plugin` family and its kinds, before the engine starts (a restart reconciles jobs against them). */
      register(r: KindRegistry): void {
        host.register(r);
        r.registerKind(commands.kind);
        // 8C Task 15: analyses run as cold `plugin.analyze` jobs; 17-run chooses among these analyzers.
        // A test-hooks build may widen the bundled speech analyzer's languages (Decision 24).
        setAnalyzerSource(withTestLanguages(analyzerSourceOf({ serverData: d.serverData, tables })));
        r.registerKind(analyzeKind({ serverData: d.serverData, host, tables, analyses: () => d.analyses, ort: () => locateOrt(), modelDirs: readyModelDirs(d.serverData, d.control.db), chosen: chosenModels(d.control.db) }) as unknown as KindSpec);
        // 8L Tasks 4-7: file commands run as cold `plugin.file` jobs; an import's commit and an export's placement are the runner's.
        r.registerKind(files.kind);
      },
      /** The started engine: stops go to it, its job ends feed the crash loop and `analysis.run` events (8C Task 21). */
      bind: (engine: JobEngine): void => {
        host.bind(engine);
        files.bind(engine);
        wireAnalysisJournal({ engine, journal: d.journal, log: d.log });
      },
      /**
       * Plugin host calls (Task 7) read live invokers, session branch reach and snapshots; the
       * analysis calls and `job.submit` (8C Task 16) the caches, the reach evidence and `engine`.
       */
      serve: (s: Omit<ServeSources, "analysis">, a?: Pick<AnalysisSources, "engine" | "media" | "library" | "vetted">): void =>
        host.serve(
          pluginCallDeps({
            ...s,
            ...(a === undefined
              ? {}
              : { analysis: { ...a, analyses: () => d.analyses, analyzersOf: (via) => installedAnalyzers({ serverData: d.serverData, tables }, via), generation: (cls) => host.generations.of(cls), chosen: chosenModels(d.control.db), records: (id) => egressRecords.of(id) } }),
          }),
        ),
      /** The plugin registries' service and the commands' RPC service (they need the control store, audit and fonts). */
      served: (engine: JobEngine, suggestions: NonNullable<PluginsOptions["suggestions"]>) =>
        Layer.mergeAll(layerPlugins(d.serverData, { host: host.hooks, suggestions, native }), Layer.succeed(PluginCommandsTag, commands.service(engine)), Layer.succeed(PluginFilesTag, files.service())),
    };
  });

export type PluginWiring = Effect.Success<ReturnType<typeof pluginWiring>>;

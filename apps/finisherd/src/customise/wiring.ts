// Customisation's place in the server (8I Task 7): the `customise` chain (registered by importing
// `store.ts`, before the control store opens: `server.ts` imports this module), the layer sources over
// this server data, and the person's two packs served beside installed ones (`plugin.content.get`).
// `server.ts` makes one call here once the plugin registries are served and provides what it returns
// as `CustomiseTag` to the handlers: the RPCs that read the snapshot (Task 10), and the project
// file's trust (Task 8: `agent.rules.list` and `agent.project.trust`, over `projectFiles`), and the
// layer writer `customise.set` uses (Task 10, `write.ts`), and what each project offers (Task 11a,
// `offered.ts`): the command handlers, the content packs and the analyzers ask it; and what stops a
// plugin's hooks (Task 11b, `hook-stops.ts`: `managed` and a person's per-project off), installed
// in the plugin layer, with the processes `plugin.project.set` stops; and `managed`'s `forbid.kinds`
// (Task 11c) at the surfaces that serve a kind: content reads and font catalogs, the agents' pack
// content, analyzers (commands and templates ask the offer by kind).

import { join } from "node:path";
import type { FormatTemplate, ValidationReport } from "@finisher/core-types";
import { Registry, validateManifest } from "@finisher/fin-node";
import { MANAGED_SETTINGS } from "../agent/trust.ts";
import type { ProjectTrust } from "../agent/rule-store.ts";
import type { PackContent } from "../agent/definitions/pack-content.ts";
import type { RoleCatalogue } from "../agent/definitions/roles.ts";
import { promptNames, SavedPrompts } from "../agent/saved-prompts.ts";
import { settingsPath } from "../config.ts";
import { patchSection } from "../settings-write.ts";
import type { ControlStore } from "../control/db.ts";
import type { Content } from "../plugins/content.ts";
import type { PluginHooks } from "../plugins/host/hooks.ts";
import type { PluginHostHooks } from "../plugins/host/processes.ts";
import { storeDirOf } from "../plugins/host/program.ts";
import { whatItIs } from "../plugins/provenance.ts";
import type { PluginTables } from "../plugins/tables.ts";
import { setAnalyzerOffer } from "../analysis/choose.ts";
import { PluginProjects } from "../plugins/project-store.ts";
import { realPathNative } from "../real-path.ts";
import type { ReviewStore } from "../reviews/store.ts";
import { projectFileSuggestions } from "../reviews/suggestions.ts";
import { Effect } from "effect";
import type { KindGated } from "../agent/definitions/kind-gate.ts";
import { bareId } from "../plugins/offer-filter.ts";
import { managedForbids } from "./enablement.ts";
import { hookStops, projectStop } from "./hook-stops.ts";
import { Enablement, kindRefused, refusal, staleRecommendations } from "./offered.ts";
import { stagingDir } from "./confined.ts";
import { factsOf, LocalPacks, type PackFacts, type PackRow, templateNames } from "./local-packs.ts";
import { packFolder } from "./package-files.ts";
import { layerFiles } from "./paths.ts";
import { ProjectFiles } from "./project-file.ts";
import { LayerSources, type PromptNames } from "./sources.ts";
import { CustomiseStore } from "./store.ts";
import type { Customise } from "./tag.ts";
import { LayerWriter } from "./write.ts";

export interface CustomiseWiringDeps {
  readonly serverData: string;
  readonly control: ControlStore;
  /** The plugin registries' service (`PluginsTag`): its rows and its content packs. */
  readonly plugins: { readonly tables: PluginTables; readonly content: Content };
  /** The agent runtime's roles, packs and project trust (saved prompts, `agent/saved-prompts.ts`). */
  readonly agent: {
    readonly roleCatalogue: Pick<RoleCatalogue, "promptRoleOf">;
    /** Gated by a forbidden kind or plugin (Task 11c, `agent/definitions/kind-gate.ts`): `useForbidden` installs it. */
    readonly packContent: PackContent & Partial<Pick<KindGated, "useForbidden">>;
    readonly ruleStore: { trustOf(projectId: string): ProjectTrust | undefined; moveCustomiseTrust(projectId: string, from: string, to: string): boolean };
  };
  readonly projects: { dirOf(projectId: string): string | undefined; indexedDirOf(projectId: string): string | undefined };
  readonly log: (message: string) => void;
  /** The review store (the project file's recommendations, Task 11a); absent: none are recorded. */
  readonly reviews?: { readonly store: ReviewStore };
  /** The plugin host (Task 11b: hook stops, a project's processes); absent: no plugin processes. */
  readonly host?: { readonly pluginHooks: Pick<PluginHooks, "useStops" | "guards">; readonly hooks: Pick<PluginHostHooks, "stop"> };
}

/** fin-node's validation report of the package in `dir`, for `source`. */
async function validated(dir: string, source: Parameters<typeof validateManifest>[1]): Promise<ValidationReport> {
  return JSON.parse(await validateManifest(dir, source)) as ValidationReport;
}

/**
 * An installed pack's facts from its store folder `dir` (a developer plugin's own): the folder
 * itself no link, the validator reading what is below it through no link (fin-node
 * `validate_read`), and its template names read through no link (`package-files.ts`). A
 * refusal is the pack's problem, `PLUGIN_MANIFEST_INVALID`.
 */
export async function installedFacts(dir: string, validate: (dir: string) => Promise<ValidationReport>, id: string): Promise<PackFacts> {
  packFolder(dir);
  const report = await validate(dir);
  if (!report.ok || report.manifest == null) {
    const first = (report.errors ?? [])[0];
    throw Object.assign(new Error(first?.message ?? `${id}'s manifest does not validate`), { code: first?.code ?? "PLUGIN_MANIFEST_INVALID" });
  }
  return factsOf(report.manifest, templateNames(dir, report.manifest));
}

export function customiseWiring(d: CustomiseWiringDeps): Customise {
  // One server data folder, the canonical one the installed store is read from, resolved once:
  // the person's packs, their staging folder and the layer files are never reached through a
  // link afresh at each read.
  const real = realPathNative(d.serverData);
  const store = new CustomiseStore(d.control);
  // The person's packs are validated as staged copies (`local-packs.ts`); a crashed server's go
  // first, never through a link (`confined.ts`: refused and reported, nothing deleted).
  const stage = stagingDir(real, true);
  if ("error" in stage) d.log(`finisherd: a person's packs are not checked until it is fixed: ${stage.error}`);
  const packs = new LocalPacks({
    serverData: real,
    validate: (dir) => validated(dir, whatItIs.personClass),
    canonical: { style: (b) => JSON.parse(Registry.canonicalStyle(b)) as unknown, template: (b) => JSON.parse(Registry.canonicalTemplate(b)) as FormatTemplate },
    log: d.log,
  });
  const prompts = new SavedPrompts({ serverData: real, packs: d.agent.packContent, roleOf: (pack, name, viewer) => d.agent.roleCatalogue.promptRoleOf(pack, name, viewer), dirOf: (id) => d.projects.dirOf(id) ?? d.projects.indexedDirOf(id), trustOf: (id) => d.agent.ruleStore.trustOf(id) });
  const { tables } = d.plugins;
  const projectFiles = new ProjectFiles({ dirOf: (id) => d.projects.dirOf(id) ?? d.projects.indexedDirOf(id), trustOf: (id) => d.agent.ruleStore.trustOf(id) });
  const sources = new LayerSources({
    files: layerFiles(real, { settings: settingsPath(real), managed: join(real, MANAGED_SETTINGS) }),
    store,
    packs,
    rows: () =>
      tables.installed().flatMap((r): PackRow[] => {
        const full = tables.installedFull(r.id);
        return full === undefined ? [] : [{ id: full.id, version: full.version, dir: full.dir, kind: full.kind, enabled: full.enabled, state: full.state, source: full.source }];
      }),
    factsOfRow: (row) => installedFacts(storeDirOf(real, row), (dir) => validated(dir, whatItIs.validateClass(row)), row.id),
    prompts: (projectId, dir): PromptNames => promptNames(prompts.list(projectId, undefined, dir)),
    project: (projectId, dir) => projectFiles.layer(projectId, dir),
  });
  d.plugins.content.useLocal(packs.content());
  const writer = new LayerWriter({ serverData: real, store, patchSection, trust: d.agent.ruleStore });
  const people = new PluginProjects(d.control);
  const recommendations = d.reviews === undefined ? undefined : projectFileSuggestions(d.reviews.store);
  const enablement = new Enablement({
    sources,
    rows: () => tables.installed(),
    people,
    // A run's project is open; an indexed one is read only from a folder the chain captured.
    dirOf: (id) => d.projects.dirOf(id),
    ...(recommendations === undefined ? {} : { stale: staleRecommendations(recommendations, projectFiles) }),
    log: d.log,
  });
  // Content and analyzers of a project ask what it offers (hooks never do), a content read by its kind.
  d.plugins.content.useOffer((projectId, pluginId, where, kind) => enablement.check(projectId, pluginId, where, kind));
  // An analysis resolves the open project (`project`): its project file is read from the open folder.
  // Uninstalled at the server's close (`close`), so a later server in this process announces its own.
  const restoreOffer = setAnalyzerOffer((projectId) => Effect.map(enablement.offer(projectId, "open"), (o) => (id: string) => (o.kindForbidden("analyzers") ? kindRefused(projectId, bareId(id), "analyzers") : refusal(projectId, o.get(id)))));
  // A kind `managed` forbids, where it is served without an offer (Task 11c): font catalogs (from the
  // next sync: this one, each plugin change and each `fonts.*` read) and the agents' roles, prompts and skills.
  // A plugin `managed` forbids is served from nowhere, these included (a readable file's: an
  // unreadable one forbids no kind and no plugin here, as at the hook stops).
  const forbiddenNow = (kind: string, pluginId: string): boolean => managedForbids(sources.managedNow(), kind, pluginId);
  d.plugins.content.useForbidden(forbiddenNow);
  Effect.runFork(d.plugins.content.sync());
  d.agent.packContent.useForbidden?.(forbiddenNow);
  // A person's per-project off and `managed` stop hook handlers (never a profile or a project file).
  const host = d.host;
  host?.pluginHooks.useStops(hookStops({ managed: () => sources.managedNow(), person: (projectId, pluginId) => people.get(projectId, pluginId) }));
  const pluginHooks =
    host === undefined
      ? undefined
      : {
          guards: (id: string) => host.pluginHooks.guards(id),
          stop: projectStop(host.hooks),
        };
  return {
    store,
    sources,
    projectFiles,
    packs: async () => (await sources.build()).snapshot.packs,
    writer,
    log: d.log,
    enablement,
    people,
    ...(recommendations === undefined ? {} : { recommendations }),
    ...(pluginHooks === undefined ? {} : { pluginHooks }),
    close: restoreOffer,
  };
}

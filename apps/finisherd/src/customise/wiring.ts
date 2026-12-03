// Customisation's place in the server (8I Task 7): the `customise` chain (registered by importing
// `store.ts`, before the control store opens: `main.ts` imports this module), the layer sources over
// this server data, and the person's two packs served beside installed ones (`plugin.content.get`).
// `main.ts` makes one call here once the plugin registries are served and provides what it returns
// as `CustomiseTag` to the handlers: the RPCs that read the snapshot (Task 10), and the project
// file's trust (Task 8: `agent.rules.list` and `agent.project.trust`, over `projectFiles`), and the
// layer writer `customise.set` uses (Task 10, `write.ts`), and what each project offers (Task 11a,
// `offered.ts`): the command handlers, the content packs and the analyzers ask it.

import { join } from "node:path";
import type { FormatTemplate, ValidationReport } from "@finisher/core-types";
import { Registry, validateManifest } from "@finisher/fin-node";
import { MANAGED_SETTINGS } from "../agent/trust.ts";
import type { ProjectTrust } from "../agent/rule-store.ts";
import type { Role } from "../agent/roles.ts";
import { promptNames, SavedPrompts } from "../agent/saved-prompts.ts";
import { settingsPath } from "../config.ts";
import { patchSection } from "../settings-write.ts";
import type { ControlStore } from "../control/db.ts";
import type { Content } from "../plugins/content.ts";
import { storeDirOf } from "../plugins/host/program.ts";
import { whatItIs } from "../plugins/provenance.ts";
import type { PluginTables } from "../plugins/tables.ts";
import { setAnalyzerOffer } from "../analysis/choose.ts";
import { PluginProjects } from "../plugins/project-store.ts";
import { realPathNative } from "../real-path.ts";
import type { ReviewStore } from "../reviews/store.ts";
import { projectFileSuggestions } from "../reviews/suggestions.ts";
import { Effect } from "effect";
import { Enablement, refusal, staleRecommendations } from "./offered.ts";
import { stagingDir } from "./confined.ts";
import { factsOf, LocalPacks, type PackFacts, type PackRow, templateNames } from "./local-packs.ts";
import { referencedTree } from "./package-files.ts";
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
  /** The agent runtime's roles and project trust (saved prompts, `agent/saved-prompts.ts`, over this server data). */
  readonly agent: { readonly roles: ReadonlyMap<string, Role>; readonly ruleStore: { trustOf(projectId: string): ProjectTrust | undefined; moveCustomiseTrust(projectId: string, from: string, to: string): boolean } };
  readonly projects: { dirOf(projectId: string): string | undefined; indexedDirOf(projectId: string): string | undefined };
  readonly log: (message: string) => void;
  /** The review store (the project file's recommendations, Task 11a); absent: none are recorded. */
  readonly reviews?: { readonly store: ReviewStore };
}

/** fin-node's validation report of the package in `dir`, for `source`. */
async function validated(dir: string, source: Parameters<typeof validateManifest>[1]): Promise<ValidationReport> {
  return JSON.parse(await validateManifest(dir, source)) as ValidationReport;
}

/**
 * An installed pack's facts from its store folder `dir`: what the validator reads there (the
 * folder, its manifest and the paths the manifest names) is no link before it runs, its template
 * names are read through no link, and that is unchanged after (`package-files.ts`). The native
 * validator opens files by path and follows a link, so a linked `templates/` or pack folder is
 * refused before it runs. A refusal is the pack's problem, `PLUGIN_MANIFEST_INVALID`.
 */
export async function installedFacts(dir: string, validate: (dir: string) => Promise<ValidationReport>, id: string): Promise<PackFacts> {
  const before = referencedTree(dir);
  const report = await validate(dir);
  if (!report.ok || report.manifest == null) {
    const first = (report.errors ?? [])[0];
    throw Object.assign(new Error(first?.message ?? `${id}'s manifest does not validate`), { code: first?.code ?? "PLUGIN_MANIFEST_INVALID" });
  }
  const facts = factsOf(report.manifest, templateNames(dir, report.manifest));
  if (referencedTree(dir) !== before) throw Object.assign(new Error(`${id}'s package changed while read`), { code: "PLUGIN_MANIFEST_INVALID" });
  return facts;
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
  const prompts = new SavedPrompts({ serverData: real, roles: d.agent.roles, dirOf: (id) => d.projects.dirOf(id) ?? d.projects.indexedDirOf(id), trustOf: (id) => d.agent.ruleStore.trustOf(id) });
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
  // Content and analyzers of a project ask what it offers (hooks never do).
  d.plugins.content.useOffer((projectId, pluginId, where) => enablement.check(projectId, pluginId, where));
  // An analysis resolves the open project (`project`): its project file is read from the open folder.
  setAnalyzerOffer((projectId) => Effect.map(enablement.offer(projectId, "open"), (o) => (id: string) => refusal(projectId, o.get(id))));
  return { store, sources, projectFiles, packs: async () => (await sources.build()).snapshot.packs, writer, enablement, people, ...(recommendations === undefined ? {} : { recommendations }) };
}

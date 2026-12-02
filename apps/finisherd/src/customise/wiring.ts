// Customisation's place in the server (8I Task 7): the `customise` chain (registered by importing
// `store.ts`, before the control store opens: `main.ts` imports this module), the layer sources over
// this server data, and the person's two packs served beside installed ones (`plugin.content.get`).
// `main.ts` makes one call here once the plugin registries are served; the RPCs that read the
// snapshot (Task 10) and the project file's trust (Task 8) build on what it returns.

import { rmSync } from "node:fs";
import { join } from "node:path";
import type { ValidationReport } from "@finisher/core-types";
import { validateManifest } from "@finisher/fin-node";
import { MANAGED_SETTINGS } from "../agent/trust.ts";
import type { ProjectTrust } from "../agent/rule-store.ts";
import type { Role } from "../agent/roles.ts";
import { SavedPrompts } from "../agent/saved-prompts.ts";
import { settingsPath } from "../config.ts";
import type { ControlStore } from "../control/db.ts";
import type { Content } from "../plugins/content.ts";
import { storeDirOf } from "../plugins/host/program.ts";
import { whatItIs } from "../plugins/provenance.ts";
import type { PluginTables } from "../plugins/tables.ts";
import { realPathNative } from "../real-path.ts";
import { factsOf, LocalPacks, type PackRow, templateNames } from "./local-packs.ts";
import { layerFiles, serverPackDir, userPackDir } from "./paths.ts";
import { LayerSources, type PromptNames } from "./sources.ts";
import { CustomiseStore } from "./store.ts";

export interface CustomiseWiringDeps {
  readonly serverData: string;
  readonly control: ControlStore;
  /** The plugin registries' service (`PluginsTag`): its rows and its content packs. */
  readonly plugins: { readonly tables: PluginTables; readonly content: Content };
  /** The agent runtime's roles and project trust (saved prompts, `agent/saved-prompts.ts`). */
  readonly agent: { readonly rules: { readonly serverData: string }; readonly roles: ReadonlyMap<string, Role>; readonly ruleStore: { trustOf(projectId: string): ProjectTrust | undefined } };
  readonly projects: { dirOf(projectId: string): string | undefined; indexedDirOf(projectId: string): string | undefined };
}

export interface Customise {
  readonly store: CustomiseStore;
  readonly sources: LayerSources;
}

/** fin-node's validation report of the package in `dir`, for `source`. */
async function validated(dir: string, source: Parameters<typeof validateManifest>[1]): Promise<ValidationReport> {
  return JSON.parse(await validateManifest(dir, source)) as ValidationReport;
}

export function customiseWiring(d: CustomiseWiringDeps): Customise {
  const real = realPathNative(d.serverData);
  const store = new CustomiseStore(d.control);
  // The person's packs are validated as staged copies (`local-packs.ts`); a crashed server's go first.
  const stage = join(d.serverData, "tmp", "local-packs");
  rmSync(stage, { recursive: true, force: true });
  const packs = new LocalPacks({ dirs: { server: serverPackDir(d.serverData), user: userPackDir(d.serverData) }, validate: (dir) => validated(dir, whatItIs.personClass), stage });
  const prompts = new SavedPrompts({ serverData: d.agent.rules.serverData, roles: d.agent.roles, dirOf: (id) => d.projects.dirOf(id) ?? d.projects.indexedDirOf(id), trustOf: (id) => d.agent.ruleStore.trustOf(id) });
  const { tables } = d.plugins;
  const sources = new LayerSources({
    files: layerFiles(d.serverData, { settings: settingsPath(d.serverData), managed: join(d.serverData, MANAGED_SETTINGS) }),
    store,
    packs,
    rows: () =>
      tables.installed().flatMap((r): PackRow[] => {
        const full = tables.installedFull(r.id);
        return full === undefined ? [] : [{ id: full.id, version: full.version, dir: full.dir, kind: full.kind, enabled: full.enabled, state: full.state, source: full.source }];
      }),
    factsOfRow: async (row) => {
      const dir = storeDirOf(real, row);
      const report = await validated(dir, whatItIs.validateClass(row));
      if (!report.ok || report.manifest == null) {
        const first = (report.errors ?? [])[0];
        throw Object.assign(new Error(first?.message ?? `${row.id}'s manifest does not validate`), { code: first?.code ?? "PLUGIN_MANIFEST_INVALID" });
      }
      return factsOf(report.manifest, templateNames(dir, report.manifest));
    },
    prompts: (projectId): PromptNames => {
      const listed = prompts.list(projectId);
      const from = (source: string) => listed.prompts.filter((p) => p.source === source).map((p) => p.name);
      return { settings: from("settings"), project: [...from("project"), ...(listed.shadowed ?? []).filter((s) => s.source === "project").map((s) => s.name)], bundle: from("bundle") };
    },
  });
  d.plugins.content.useLocal(packs.content());
  return { store, sources };
}

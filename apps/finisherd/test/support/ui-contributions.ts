// Rows and manifests for `plugin.ui.contributions`' tests and bench (8K Task 7): installed rows as
// `control.db` holds them and each version's `contributes.ui`, read through a counting reader in
// place of the stored manifest (`storedUi`), so a test sees every read.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { UiContributions } from "@finisher/core-types";
import type { InstalledFull } from "../../src/plugins/tables.ts";
import type { ReadUi } from "../../src/plugins/ui/contributions.ts";

/** An installed row (`enabled`, `active`, a content pack unless said). */
export function row(id: string, over: Partial<InstalledFull> = {}): InstalledFull {
  return {
    id,
    version: "1.0.0",
    source: "registry",
    kind: "content",
    enabled: true,
    state: "active",
    autoUpdate: false,
    installedBy: "console:owner",
    installedAt: 1,
    treeHash: "a".repeat(64),
    dir: `store/${id}/1.0.0`,
    ...over,
  } as unknown as InstalledFull;
}

/** A reader over `uis` (by plugin id) that counts its reads by `<id>@<version>`. */
export function countingReader(uis: ReadonlyMap<string, UiContributions | undefined>): { readonly read: ReadUi; readonly reads: Map<string, number> } {
  const reads = new Map<string, number>();
  return {
    reads,
    read: async (r) => {
      const key = `${r.id}@${r.version}`;
      reads.set(key, (reads.get(key) ?? 0) + 1);
      if (!uis.has(r.id)) throw new Error(`${r.id}: no manifest`);
      return uis.get(r.id);
    },
  };
}

/** A plugin's UI touching most kinds: a pane, an inspector, a menu, a theme, two tools. */
export function richUi(id: string): UiContributions {
  return {
    surfaces: { panes: [{ id: "looks", title: "pane.looks", body: [] }], statusItems: [{ id: "status", text: "status.text" }] },
    inspectors: [{ id: "grade", title: "inspector.grade", for: "item:clip", entries: [] }],
    menus: [{ where: "palette", command: "apply" }],
    themes: [{ name: "midnight", base: "dark", tokens: {} }],
    tools: [
      { id: "crop-tool", title: "tool.crop", on: "preview", gesture: "rect", space: "canvas", commit: { command: "crop" }, label: "tool.crop.label" },
      { id: "spot-tool", title: "tool.spot", on: "preview", gesture: "point", space: "item", commit: { command: "spot" }, label: "tool.spot.label" },
    ],
    layouts: [{ name: "edit", docks: [{ zone: "left", surfaces: [`${id}:looks`, "inspector"] }] }],
  } as unknown as UiContributions;
}

/** A content pack in `serverData`'s store with `ui`, as an install placed it; `requires` lists its kinds. */
export function placePack(serverData: string, id: string, ui: object, kinds: ReadonlyArray<string>): InstalledFull {
  const dir = `store/${id}/1.0.0-000000000000`;
  const at = join(serverData, "plugins", ...dir.split("/"));
  mkdirSync(at, { recursive: true });
  const manifest = {
    manifestVersion: 1,
    id,
    version: "1.0.0",
    kind: "content",
    license: "MIT",
    publisher: { name: "Acme" },
    hostApi: "^1.6.0",
    preview: kinds,
    requires: [...kinds.map((k) => `kind:${k}`), "field:preview"],
    contributes: { ui },
  };
  writeFileSync(join(at, "finisher-plugin.json"), JSON.stringify(manifest));
  return row(id, { dir });
}

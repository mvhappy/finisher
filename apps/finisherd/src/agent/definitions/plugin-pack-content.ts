// The server's `PackContent` over its installed plugins (8J Tasks 9 to 11): `control.db`'s rows
// and each one's folder, through `pack-content.ts`'s `manifestPackContent`.
import type { ControlStore } from "../../control/db.ts";
import { storeDirOf } from "../../plugins/host/program.ts";
import { PluginTables } from "../../plugins/tables.ts";
import { type LivePackContent, manifestPackContent } from "./pack-content.ts";

/** The enabled plugins' validated agent content, read from `serverData`'s plugin store. */
export function pluginPackContent(control: ControlStore, serverData: string, log: (message: string) => void): LivePackContent {
  const tables = new PluginTables(control);
  return manifestPackContent({
    rows: () => tables.installed().flatMap((r) => tables.installedFull(r.id) ?? []),
    key: () => JSON.stringify(tables.installed().map((r) => [r.id, r.version, r.enabled, r.state])),
    onChange: (f) => void tables.onChange(f),
    dirOf: (row) => storeDirOf(serverData, row),
    log,
  });
}

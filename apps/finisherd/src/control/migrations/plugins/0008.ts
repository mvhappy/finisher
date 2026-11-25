// plugins 0008 (#550, arch D54 for `plugin:` names): every command spelling an installed
// plugin's manifests have named, its current names and aliases (`plugin_command_names`), so
// rules, remembered allows and hooks tie a plugin command's old spellings to it. A row per
// `(pluginId, spelling)` (the bare command name); `setId` groups the spellings of one command
// across versions (sets are only ever merged, never split, and rows never deleted, also on
// uninstall); `live` is whether the installed version runs the spelling, and `command` the
// current name it stood for when a manifest last named it (itself for a current name, the
// command it is an alias of otherwise; kept when it stops being live). The rows of
// plugins installed before this migration are written at start (`command-names.ts`).
// Frozen once merged: never edit.
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

export const plugins0008: Migration = {
  n: 8,
  up: (db: DatabaseSync) => {
    db.exec(`CREATE TABLE plugin_command_names (
  pluginId TEXT NOT NULL,
  spelling TEXT NOT NULL,
  setId INTEGER NOT NULL CHECK (setId > 0),
  live INTEGER NOT NULL DEFAULT 0 CHECK (live IN (0, 1)),
  command TEXT NOT NULL,
  PRIMARY KEY (pluginId, spelling)
) WITHOUT ROWID;
CREATE INDEX plugin_command_names_set ON plugin_command_names (pluginId, setId);`);
  },
};

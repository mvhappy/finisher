// plugins 0015 (8K Task 10, Decision 8; plugins-first-class §5.4): a person's "let this plugin's
// surfaces edit this project" (`plugin.ui.edit.set`). One row per plugin and project: present,
// a `writes: true` command a person starts from one of the plugin's surfaces in that project runs
// without the host's confirmation (an agent-originated surface write is always confirmed: the row
// is never read for one); `setBy` is the person (`<kind>:<id>`), `setAt` the time (ms). Absent is
// "confirm". Cleared on uninstall (`tables.ts` `deletePlugin`), unlike a per-project switch.
// Frozen once merged: never edit.
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

export const plugins0015: Migration = {
  n: 15,
  up: (db: DatabaseSync) => {
    db.exec(`
      CREATE TABLE plugin_ui_edit (
        plugin TEXT NOT NULL, project TEXT NOT NULL, setBy TEXT NOT NULL, setAt INTEGER NOT NULL,
        PRIMARY KEY (plugin, project)) WITHOUT ROWID;
    `);
  },
};

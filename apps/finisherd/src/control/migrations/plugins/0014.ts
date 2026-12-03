// plugins 0014 (8I Task 11a; plugins-first-class §4.6): a person's own per-project switch of a
// plugin (`plugin.project.set`). One row per project and plugin: `enabled` 0 keeps the plugin's
// commands, content and analyzers out of that project, 1 records that the person lifted it (the
// other terms of enablement still apply); `by` is the person (`<kind>:<id>`), `at` the time. No
// row is "not narrowed by the person". Pins live in the op log and hooks are untouched: neither
// reads this table here (a person's per-project hook stop is Task 11b's). A row may name a plugin
// no longer installed, so a reinstall keeps the person's choice.
// Frozen once merged: never edit.
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

export const plugins0014: Migration = {
  n: 14,
  up: (db: DatabaseSync) => {
    db.exec(`
      CREATE TABLE plugin_project (
        projectId TEXT NOT NULL, pluginId TEXT NOT NULL, enabled INTEGER NOT NULL CHECK (enabled IN (0, 1)),
        by TEXT NOT NULL, at INTEGER NOT NULL, PRIMARY KEY (projectId, pluginId)) WITHOUT ROWID;
    `);
  },
};

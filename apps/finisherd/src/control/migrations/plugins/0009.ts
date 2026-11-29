// plugins 0009 (8J Task 1, fc §6.5, owner answer 15): a crash loop counted and blocking per
// project. A row per `(pluginId, scope)` whose loop has not been ended: `scope` is a project's
// id or `library:<id>` (`jobs/job-scope.ts`); the server-wide loop stays the plugin row's
// `state: crashLoop`, never a row here. `since` is when it began (ms). A person's
// `plugin.enable` deletes rows, `plugin.remove` deletes the plugin's, an update keeps them.
// Frozen once merged: never edit.
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

export const plugins0009: Migration = {
  n: 9,
  up: (db: DatabaseSync) => {
    db.exec(`CREATE TABLE plugin_crash_loops (
  pluginId TEXT NOT NULL,
  scope TEXT NOT NULL CHECK (scope <> ''),
  since INTEGER NOT NULL,
  PRIMARY KEY (pluginId, scope)
) WITHOUT ROWID;`);
  },
};

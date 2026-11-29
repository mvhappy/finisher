// plugins 0010 (8J Task 2, Decision 4; plugins-first-class §14.0 answer 10): "agents may call
// this plugin unasked", per plugin. `1` unasked, `0` ask, NULL when the plugin holds neither `net`
// nor `secrets` (the question does not arise). Rows installed before this migration hold NULL
// until their next install or update writes the record; a plugin holding `net` or `secrets` is
// then asked about, since NULL is never `1`.
// Frozen once merged: never edit.
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

export const plugins0010: Migration = {
  n: 10,
  up: (db: DatabaseSync) => {
    db.exec("ALTER TABLE plugins ADD COLUMN agentsUnasked INTEGER CHECK (agentsUnasked IN (0, 1))");
  },
};

// plugins 0011 (8C Task 29, owner decision 2026-11-27): the model choice. A `model_choices` row
// per model a person chose for a plugin on this server (`models.choose`), keyed by the plugin and
// the model's SHA-256 (a file set's digest), with when it was chosen. Only chosen models are
// fetched, and an analysis runs on chosen models alone; unchoosing deletes the row (the files
// stay until `finisherd models rm`). A new hash of a model (a plugin update) is a new choice.
// Nothing is chosen by this migration: models already fetched wait for a person's choice.
// Frozen once merged: never edit.
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

export const plugins0011: Migration = {
  n: 11,
  up: (db: DatabaseSync) => {
    db.exec(`CREATE TABLE model_choices (
  plugin_id TEXT NOT NULL,
  sha256 TEXT NOT NULL CHECK (length(sha256) = 64),
  chosen_at INTEGER NOT NULL,
  PRIMARY KEY (plugin_id, sha256)
) WITHOUT ROWID;`);
  },
};

// customise 0001 (8I Task 7, plan Decision 5; plugins-first-class §4.2, §4.7): the `local` layer,
// profile and keymap pins, and the evidence of guarded values. Frozen once merged: never edit.
// None of it travels: it is this machine's (§4.2), never a field of a file a person edits.
//
// - `customise_local`: one row per project, its `local` layer document (8I Decision 4: `{values?,
//   names?, profiles?}`) as JSON; no row is an empty layer.
// - `customise_pins`: what a person switched on, pinned `{id, sha256}` per layer and project
//   (`''` for none) and kind (Task 13 writes them).
// - `customise_evidence`: a guarded value's or `@local` definition's hash as `customise.set` (or
//   an acknowledgement) recorded it (Task 15 writes them).
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

export const customise0001: Migration = {
  n: 1,
  up: (db: DatabaseSync) => {
    db.exec(`
      CREATE TABLE customise_local (
        projectId TEXT PRIMARY KEY, doc TEXT NOT NULL, updatedBy TEXT NOT NULL, updatedAt INTEGER NOT NULL) WITHOUT ROWID;
      CREATE TABLE customise_pins (
        layer TEXT NOT NULL CHECK (layer IN ('server', 'user', 'project', 'local')), projectId TEXT NOT NULL DEFAULT '',
        kind TEXT NOT NULL CHECK (kind IN ('profile', 'keymap')), id TEXT NOT NULL, sha256 TEXT NOT NULL,
        pinnedBy TEXT NOT NULL, pinnedAt INTEGER NOT NULL, PRIMARY KEY (layer, projectId, kind, id)) WITHOUT ROWID;
      CREATE TABLE customise_evidence (
        layer TEXT NOT NULL CHECK (layer IN ('server', 'user', 'project', 'local')), projectId TEXT NOT NULL DEFAULT '',
        key TEXT NOT NULL, sha256 TEXT NOT NULL, by TEXT NOT NULL, at INTEGER NOT NULL,
        PRIMARY KEY (layer, projectId, key)) WITHOUT ROWID;
    `);
  },
};

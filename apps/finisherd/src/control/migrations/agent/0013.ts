// agent 0013 (plan 7G Task 10, Decisions 9, 13 and 20: the one 7G agent migration). Frozen once
// merged: never edit, add 0014. The table is additive, so `minReaderVersion` stays 8.
//
// - `asset_placements`: each copy `asset.probe {place: true}` placed into a project's `assets/`
//   from its agent workspace, by `(projectId, path)` (`path` relative to the project folder,
//   `assets/<stem>-<blake3:16>.<ext>`: one row per content, as one file), with its full
//   `blake3`, the workspace session it came from (`null` for `workspace/shared/`), when it was
//   last placed (`at`) and when a commit first named it (`committedAt`, set by the commit
//   handler). `workspace gc` (Task 11) proposes a placement only while `committedAt` is null.
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

export const agent0013: Migration = {
  n: 13,
  up: (db: DatabaseSync) => {
    db.exec(`
      CREATE TABLE asset_placements (
        projectId TEXT NOT NULL,
        path TEXT NOT NULL,
        blake3 TEXT NOT NULL,
        sessionId TEXT,
        at INTEGER NOT NULL,
        committedAt INTEGER,
        PRIMARY KEY (projectId, path)
      );
      CREATE INDEX asset_placements_uncommitted ON asset_placements (projectId, committedAt);
    `);
  },
};

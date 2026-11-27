// media 0004 (6E plan Task 28, owner decision 2026-11-27): the changed files a person kept the old
// one over. Frozen once merged: never edit, add 0005. No foreign key leaves the chain.
//
// - `declined_files`: one row per project asset and file fingerprint a person declined
//   (`fin asset refresh --keep`): that file is never refreshed to on its own (Task 27 condition
//   7) and not offered again, whether or not the server vetted the asset. Dropped with its
//   asset. Server-local, never in a project.
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

export const media0004: Migration = {
  n: 4,
  up: (db: DatabaseSync) => {
    db.exec(`
      CREATE TABLE declined_files (
        projectId TEXT NOT NULL, asset TEXT NOT NULL, fingerprint TEXT NOT NULL, declinedAt INTEGER NOT NULL,
        PRIMARY KEY (projectId, asset, fingerprint)) WITHOUT ROWID;
    `);
  },
};

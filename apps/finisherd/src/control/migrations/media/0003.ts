// media 0003 (arch D40, plan arch-schema9 Task 11 point 2): what each asset's file was when its
// whole hash was last read. Frozen once merged: never edit, add 0004. No foreign key leaves the
// chain.
//
// - `hash_marks`: one row per project asset and record fingerprint whose file this server read
//   whole or confirmed: the file's whole hash (`contentHash`) and its size, mtime (ns, decimal)
//   and identity (`dev`/`ino`, decimal) at that read. Keyed by the fingerprint too, so branches
//   whose records name different files for one asset keep a mark each. A later stat that moved
//   while the sampled fingerprint did not has the file hashed again (`media/hash-fill.ts`).
//   Server-local, never in a project.
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

export const media0003: Migration = {
  n: 3,
  up: (db: DatabaseSync) => {
    db.exec(`
      CREATE TABLE hash_marks (
        projectId TEXT NOT NULL, asset TEXT NOT NULL, fingerprint TEXT NOT NULL, contentHash TEXT NOT NULL,
        size INTEGER NOT NULL, mtimeNs TEXT NOT NULL, dev TEXT NOT NULL, ino TEXT NOT NULL, markedAt INTEGER NOT NULL,
        PRIMARY KEY (projectId, asset, fingerprint)) WITHOUT ROWID;
    `);
  },
};

// media 0002 (arch D40, plan arch-schema9 Task 7, owner decision 1 of 2026-11-23): the linked
// folders. Frozen once merged: never edit, add 0003. No foreign key leaves the chain.
//
// - `linked_folders`: one row per folder outside the project and every library that a record
//   names as a root (`{kind: "folder", id}`): registered when a commit consumes the probe of a
//   file below it, or mapped by the owner (`media.folder.map`) under the id another server
//   gave it. `root` is canonical and absolute (user content: never journaled or audited),
//   `rootKey` its lookup key (NFC, `/` separators, no trailing one; case-folded for a
//   Windows-style path). A linked folder is not scanned, indexed or searchable and grants
//   nothing by itself. `createdBy` is `<principal kind>:<id>`.
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

export const media0002: Migration = {
  n: 2,
  up: (db: DatabaseSync) => {
    db.exec(`
      CREATE TABLE linked_folders (
        id TEXT PRIMARY KEY, root TEXT NOT NULL, rootKey TEXT NOT NULL,
        createdAt INTEGER NOT NULL, createdBy TEXT NOT NULL) WITHOUT ROWID;
      CREATE INDEX linked_folders_rootKey ON linked_folders (rootKey);
    `);
  },
};

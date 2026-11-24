// agent 0016 (arch D41, #303; plan `2026-11-23-arch-seen-rev.md` Task 4: read cursors). Frozen
// once merged: never edit, add 0017. The table is additive, so `minReaderVersion` stays 15.
//
// - `read_cursors`: for each `agent` and `mcp` author (the stamped one, `stampedAuthor`), project
//   and branch id, the rev the author last read there and the generation (`incarnation`, `n`) it
//   was read at; `at` is when the row last changed. A row is written only by `branch.seen.ack`
//   (a receipt the server issued for a delivered interval) and by the first committed write of
//   an author on a branch (the commit's base). The chain stamps a write's `seenRev` from it.
// - An older server (formatVersion 15) ignores the table: it stamps no `seenRev`, so its agents'
//   writes are rebased as before D41. A row of an ended session's author is deleted with the
//   session's other state (`store-ledger.ts`).
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

export const agent0016: Migration = {
  n: 16,
  up: (db: DatabaseSync) => {
    db.exec(`
      CREATE TABLE read_cursors (
        author TEXT NOT NULL,
        projectId TEXT NOT NULL,
        branch TEXT NOT NULL,
        rev INTEGER NOT NULL CHECK (rev >= 0),
        incarnation TEXT NOT NULL,
        generation INTEGER NOT NULL CHECK (generation >= 0),
        at INTEGER NOT NULL,
        PRIMARY KEY (author, projectId, branch)
      );
    `);
  },
};

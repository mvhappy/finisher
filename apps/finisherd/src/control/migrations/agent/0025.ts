// agent 0025 (8J Task 12; plugins-first-class §4.1). Frozen once merged: never edit, add 0026.
// The chain's `minReaderVersion` is 25 from this step: a reader at 24 or below knows nothing of
// `roleSnapshot`, so after a rollback it would run the role loaded now over the one a session
// pinned (dropping a deny the session started under); it refuses the database instead
// (`CONTROL_DB_TOO_NEW`).
//
// - `sessions.promptId` and `sessions.promptSha256`: the saved prompt's id and RFC 8785 canonical
//   JSON SHA-256 when started from one (`trigger: savedPrompt`), NULL otherwise or on older rows.
// - `sessions.roleSnapshot`: the role's whole definition as the session started (JSON: its rules,
//   prompt, spawn roles and the rest), so a resume whose role changed keeps it (agent 0010's
//   `tools` precedent) rather than silently swapping it. NULL on rows from before this step: such a
//   session runs the role loaded now and says so (`roleChanged`, `pinned: false`).
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

export const agent0025: Migration = {
  n: 25,
  up: (db: DatabaseSync) => {
    db.exec(`
      ALTER TABLE sessions ADD COLUMN promptId TEXT;
      ALTER TABLE sessions ADD COLUMN promptSha256 TEXT;
      ALTER TABLE sessions ADD COLUMN roleSnapshot TEXT;
    `);
  },
};

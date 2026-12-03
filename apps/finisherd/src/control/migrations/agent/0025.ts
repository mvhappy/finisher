// agent 0025 (8J Task 12; plugins-first-class §4.1). Frozen once merged: never edit, add 0026.
// All three columns are additive and nullable, so `minReaderVersion` stays 23: an older server
// ignores them (as with agent 0010's `tools`).
//
// - `sessions.promptId` and `sessions.promptSha256`: the saved prompt's id and RFC 8785 canonical
//   JSON SHA-256 when started from one (`trigger: savedPrompt`), NULL otherwise or on older rows.
// - `sessions.roleRules`: the role's `Rule[]` layer as the session started (JSON), so a resume
//   whose role definition changed keeps the stored rules (agent 0010's `tools` precedent) rather
//   than silently swapping them.
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

export const agent0025: Migration = {
  n: 25,
  up: (db: DatabaseSync) => {
    db.exec(`
      ALTER TABLE sessions ADD COLUMN promptId TEXT;
      ALTER TABLE sessions ADD COLUMN promptSha256 TEXT;
      ALTER TABLE sessions ADD COLUMN roleRules TEXT;
    `);
  },
};

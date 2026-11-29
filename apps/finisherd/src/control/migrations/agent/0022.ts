// agent 0022 (8J Task 5; plugins-first-class §3.2, §4.1). Frozen once merged: never edit, add
// 0023. The columns are additive, but `minReaderVersion` is 22 from this step (`store.ts`): an
// older server (formatVersion 15–21) would start sessions without them, and recognise a critic
// by its name, so it refuses a v22 database (`CONTROL_DB_TOO_NEW`) rather than fail open.
//
// - `sessions.roleId`: the role's qualified id (`@publisher/name:<local>`), `roleSha256`: the
//   SHA-256 of its definition's RFC 8785 canonical JSON as the session started with it, and
//   `roleCritic`: whether that definition declared `critic: true` (1 or 0). The `auto` merge
//   gate compares the person's recorded `{id, sha256}` with these, never with the role as loaded
//   now; `role` keeps the local name (branch names, the session author).
// - A row from before this migration has all three NULL: such a session is never a critic (it
//   has no hash a record could match), and no `autoMerge.roles` entry admits it.
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

export const agent0022: Migration = {
  n: 22,
  up: (db: DatabaseSync) => {
    db.exec(`
      ALTER TABLE sessions ADD COLUMN roleId TEXT;
      ALTER TABLE sessions ADD COLUMN roleSha256 TEXT;
      ALTER TABLE sessions ADD COLUMN roleCritic INTEGER;
    `);
  },
};

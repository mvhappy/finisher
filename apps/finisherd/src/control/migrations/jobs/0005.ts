// jobs 0005 (readiness audit CTRL-J3, owner decision D3): `idemScope` keeps the hash of what a
// job's `idemKey` was sent with (principal, project or library, branch, kind, kind version and
// params, `jobs/idem-scope.ts`), so the same key with another scope answers `IDEM_KEY_REUSED`.
// An older reader ignores the column and replays by key alone, as it always did, and a row it
// writes has no scope: a newer reader then compares that row by its own columns. So the
// chain's `minReaderVersion` stays 4. Frozen once merged: never edit.
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

export const jobs0005: Migration = {
  n: 5,
  up: (db: DatabaseSync) => {
    db.exec("ALTER TABLE jobs ADD COLUMN idemScope TEXT;");
  },
};

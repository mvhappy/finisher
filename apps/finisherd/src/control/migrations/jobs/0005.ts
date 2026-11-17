// jobs 0005 (readiness audit CTRL-J6): the engine's control state survives a restart.
// `job_engine` holds engine-wide flags (`pausedAll`: a `pause {all}` not yet resumed);
// `job_holds` holds each queued job held back while a process of its last attempt is abandoned
// and alive, with the time the hold gives up (`until`, ms). No foreign key: a hold is deleted
// when its job ends, and one left over for a missing or finished job is ignored and deleted at
// the next start. New tables only: an older reader ignores them (dispatch then resumes at its
// start, as before). Frozen once merged: never edit.
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

export const jobs0005: Migration = {
  n: 5,
  up: (db: DatabaseSync) => {
    db.exec(`
      CREATE TABLE job_engine (key TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;
      CREATE TABLE job_holds (jobId TEXT PRIMARY KEY, until INTEGER NOT NULL) WITHOUT ROWID;
    `);
  },
};

// agent 0019 (#731 (a), owner decision 2026-11-25). Frozen once merged: never edit, add 0020.
// `workspace_tombstones`: a session whose row went (`agent.session.delete`, the retention sweep)
// leaves `{projectId, sessionId, endedAt}`, written in the transaction that removes the row
// (`store-ledger.ts` `removeSessionRows`), so `workspace gc` can still collect its folder
// `workspace/<session>/` (ended, never resumable) and drops the tombstone once that folder is gone.
// Per server: a folder with neither a session row nor a tombstone (a sync peer's, a person's own)
// stays `unknown` and is never collected.
//
// **Backfill:** every session a `session_txs` row names (it proves this server ran the session:
// the rows outlive their session) whose row is gone gets a tombstone now, `endedAt` the time of
// this step (its end time went with the row). Rows with no project (written before agent 0002, of
// sessions removed before it) cannot name a folder and get none. Additive, so `minReaderVersion`
// stays 15; the accepted residual: a server before #731 (agent format ≤ 18) on this database
// removes rows without a tombstone, and those folders stay `unknown`.
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

export const agent0019: Migration = {
  n: 19,
  up: (db: DatabaseSync) => {
    db.exec(`
      CREATE TABLE workspace_tombstones (
        projectId TEXT NOT NULL,
        sessionId TEXT NOT NULL,
        endedAt INTEGER NOT NULL,
        PRIMARY KEY (projectId, sessionId)
      );
    `);
    db.prepare(
      `INSERT OR IGNORE INTO workspace_tombstones (projectId, sessionId, endedAt)
       SELECT DISTINCT t.projectId, t.sessionId, ? FROM session_txs t
       WHERE t.projectId IS NOT NULL AND NOT EXISTS (SELECT 1 FROM sessions s WHERE s.id = t.sessionId)`,
    ).run(Date.now());
  },
};

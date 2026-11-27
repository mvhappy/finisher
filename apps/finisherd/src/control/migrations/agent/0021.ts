// agent 0021 (plan 7E Task 13, Decision 18; named 0013 in the plan, renumbered at land time).
// Frozen once merged: never edit, add 0022. A new table on a new database only (no backfill: the
// app has no users), additive, so `minReaderVersion` stays 15.
//
// - `run_provider_turns`: the provider's own turn ids (Codex's) per session, with the run each
//   started in (`runSeq`) and its order in the run (`ord`: a run holds several Codex turns when a
//   held steer goes as the next one), read back after a restart or an idle close, so a rollback
//   reverts the thread to the right turn. `reverted` is set (for every turn from one on) only
//   after the provider answered a revert with success (`codex/rollback.ts`); a failed revert
//   leaves it, so a later rollback reverts those turns then.
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

export const agent0021: Migration = {
  n: 21,
  up: (db: DatabaseSync) => {
    db.exec(`
      CREATE TABLE run_provider_turns (
        sessionId TEXT NOT NULL,
        runSeq INTEGER NOT NULL,
        ord INTEGER NOT NULL,
        turnId TEXT NOT NULL,
        reverted INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (sessionId, runSeq, ord),
        UNIQUE (sessionId, turnId)
      );
    `);
  },
};

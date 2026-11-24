// agent 0015 (arch D51, #322: the neutral `toolCall` node). Frozen once merged: never edit, add
// 0016.
//
// - `nodes`: a `toolCall` row may hold both halves, its neutral part inline (`payload`) and its
//   provider input in the blob (`blobRef`), when the payload is over the inline limit. Any other
//   row still holds exactly one of the two. SQLite cannot change a CHECK in place, so the table
//   is rebuilt with its rows, columns and indexes as they were.
//
// A server before this step reads a `toolCall` as `{tool, input}` and would rebuild a built-in
// session's history wrongly from a v2 node, so the chain's `minReaderVersion` is 15 from this step.
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

export const agent0015: Migration = {
  n: 15,
  up: (db: DatabaseSync) => {
    db.exec(`
      CREATE TABLE nodes_0015 (
        id TEXT PRIMARY KEY, runId TEXT NOT NULL REFERENCES runs (id), sessionId TEXT NOT NULL,
        seq INTEGER NOT NULL, kind TEXT NOT NULL, providerId TEXT, callId TEXT, payload TEXT, blobRef TEXT,
        createdAt INTEGER NOT NULL, rolledBack INTEGER NOT NULL DEFAULT 0,
        CHECK ((payload IS NULL) <> (blobRef IS NULL) OR (kind = 'toolCall' AND payload IS NOT NULL)));
      INSERT INTO nodes_0015 (id, runId, sessionId, seq, kind, providerId, callId, payload, blobRef, createdAt, rolledBack)
        SELECT id, runId, sessionId, seq, kind, providerId, callId, payload, blobRef, createdAt, rolledBack FROM nodes;
      DROP TABLE nodes;
      ALTER TABLE nodes_0015 RENAME TO nodes;
      CREATE UNIQUE INDEX nodes_session ON nodes (sessionId, seq);
      CREATE INDEX nodes_run ON nodes (runId, seq);
      CREATE UNIQUE INDEX nodes_call ON nodes (callId, kind) WHERE callId IS NOT NULL AND kind IN ('toolCall', 'toolResult');
      CREATE INDEX nodes_blob ON nodes (sessionId, blobRef) WHERE blobRef IS NOT NULL;
    `);
  },
};

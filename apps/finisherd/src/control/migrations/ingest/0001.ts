// ingest 0001 (remote ingest Task 4, arch §20): upload sessions and the files they placed.
// Frozen once merged: never edit, add the next step. No foreign key leaves the chain.
//
// - `ingest_sessions`: one row per upload session, owned by one device (`device`, its id);
//   `bytes` and `contentHash` (`blake3:` + 64 hex) are what the device declared, `name` its NFC
//   client name (the display name), `mtimeMs` the file's modification time on the device (for
//   display; NULL when not given), `kind` what the first chunk's head sniffed as (NULL before
//   it), `chunkBytes` the size the file is cut by, `offset` the acknowledged prefix (written once
//   per chunk, after the chunk is fsynced; only grows), `rootIdentity` the project root's
//   identity at begin (compared on the open handle at placement), `tempName` the `.~fin-<ulid>.tmp`
//   temporary in `sources/` (recorded before it is created), `state`
//   `open | placing | done | failed | cancelled | expired`, `result` the finished upload's
//   `IngestResult` and `error` an end's `{code, message, details?}` (JSON text; never a file
//   name), times in ms since the epoch (`touchedAt` moves with every chunk: the idle expiry);
//   CHECKs keep the state to these six, `0 ≤ offset ≤ bytes`, sizes ≥ 1, and a `done` row with
//   its result and a `failed` one with its error, whatever a later writer does;
// - one open (`open` or `placing`) session per `(device, projectId, contentHash)`: the partial
//   index `ingest_sessions_open` (a second begin returns the first);
// - `ingest_placed`: what a session placed, per project path: its full hash, `fp2:` fingerprint,
//   size and stat (`mtimeNs`, `dev`, `ino` as decimal strings, `hash-marks.ts`'s `sameStat`), so a
//   begin of known bytes answers the placed file and the probe reuses the hash (Task 7), and the
//   session's display name.
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

export const ingest0001: Migration = {
  n: 1,
  up: (db: DatabaseSync) => {
    db.exec(`
      CREATE TABLE ingest_sessions (
        id TEXT PRIMARY KEY, device TEXT NOT NULL, projectId TEXT NOT NULL, name TEXT NOT NULL,
        bytes INTEGER NOT NULL CHECK (bytes >= 1), contentHash TEXT NOT NULL, mtimeMs INTEGER, kind TEXT,
        chunkBytes INTEGER NOT NULL CHECK (chunkBytes >= 1),
        "offset" INTEGER NOT NULL CHECK ("offset" BETWEEN 0 AND bytes), rootIdentity TEXT NOT NULL, tempName TEXT,
        state TEXT NOT NULL CHECK (state IN ('open', 'placing', 'done', 'failed', 'cancelled', 'expired')),
        result TEXT, error TEXT, createdAt INTEGER NOT NULL, touchedAt INTEGER NOT NULL,
        CHECK (state <> 'done' OR result IS NOT NULL),
        CHECK (state <> 'failed' OR error IS NOT NULL)) STRICT;
      CREATE UNIQUE INDEX ingest_sessions_open ON ingest_sessions (device, projectId, contentHash)
        WHERE state IN ('open', 'placing');
      CREATE INDEX ingest_sessions_device ON ingest_sessions (device);
      CREATE INDEX ingest_sessions_project ON ingest_sessions (projectId);
      CREATE INDEX ingest_sessions_touched ON ingest_sessions (touchedAt);
      CREATE TABLE ingest_placed (
        projectId TEXT NOT NULL, path TEXT NOT NULL, contentHash TEXT NOT NULL, fingerprint TEXT NOT NULL,
        bytes INTEGER NOT NULL, mtimeNs TEXT NOT NULL, dev TEXT NOT NULL, ino TEXT NOT NULL,
        displayName TEXT NOT NULL,
        PRIMARY KEY (projectId, path)) STRICT, WITHOUT ROWID;
      CREATE INDEX ingest_placed_hash ON ingest_placed (projectId, contentHash);
    `);
  },
};

// media 0001 (6E Task 25, OD2): the server's record of the originals it vetted itself. Frozen
// once merged: never edit, add 0002. No foreign key leaves the chain.
//
// - `vetted_originals`: one row per asset whose original this server probed for that project
//   (a probe that passed the chain's reach check) and saw committed by the same principal with
//   the probe's canonical path and fingerprint. `dev`/`ino` are the file's identity at the probe
//   (device and inode; volume serial and file index on Windows), as decimal strings. `declined`
//   is a JSON list of fingerprints a person declined or undid (Tasks 28–29). Never in a project.
// - `media_state`: server-wide values; `lastUnconfinedSessionAt` (ms) is stamped when an agent
//   session starts or takes a prompt while its sandbox is not enforced.
// - `unconfined_live`: the sessions live unconfined right now, so a start after a stop that left
//   one live stamps `lastUnconfinedSessionAt` again (its processes may have outlived the server).
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

export const media0001: Migration = {
  n: 1,
  up: (db: DatabaseSync) => {
    db.exec(`
      CREATE TABLE vetted_originals (
        projectId TEXT NOT NULL, asset TEXT NOT NULL, path TEXT NOT NULL,
        dev TEXT NOT NULL, ino TEXT NOT NULL, fingerprint TEXT NOT NULL, vettedAt INTEGER NOT NULL,
        vettedBy TEXT NOT NULL CHECK (vettedBy IN ('person', 'agent', 'mcp', 'system')),
        how TEXT NOT NULL CHECK (how IN ('probe', 'refresh')),
        declined TEXT NOT NULL DEFAULT '[]',
        PRIMARY KEY (projectId, asset)) WITHOUT ROWID;
      CREATE TABLE media_state (key TEXT PRIMARY KEY, value INTEGER NOT NULL) WITHOUT ROWID;
      CREATE TABLE unconfined_live (sessionId TEXT PRIMARY KEY, since INTEGER NOT NULL) WITHOUT ROWID;
    `);
  },
};

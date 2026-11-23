// plugins 0007 (8C Task 13, plan Decision 10): the model manager's state. A `models` row per
// model the server has fetched or is fetching, keyed by the model's SHA-256 (a file set's
// digest): its state (`fetching`, `verifying`, `ready`, `failed`), the bytes received, the last
// error, the recorded file identities (`verified`: fin-node's JSON text, never parsed here: its
// integers can exceed 2^53) and when a job last used it. `model_uses`: which enabled plugins'
// manifests name it (a model shared by two plugins is one row).
// Frozen once merged: never edit.
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

export const plugins0007: Migration = {
  n: 7,
  up: (db: DatabaseSync) => {
    db.exec(`CREATE TABLE models (
  sha256 TEXT PRIMARY KEY CHECK (length(sha256) = 64),
  id TEXT NOT NULL,
  bytes INTEGER NOT NULL CHECK (bytes >= 0),
  state TEXT NOT NULL CHECK (state IN ('fetching', 'verifying', 'ready', 'failed')),
  received INTEGER NOT NULL DEFAULT 0 CHECK (received >= 0),
  error TEXT,
  verified TEXT,
  last_used_at INTEGER,
  updated_at INTEGER NOT NULL
);
CREATE TABLE model_uses (
  sha256 TEXT NOT NULL,
  plugin_id TEXT NOT NULL,
  PRIMARY KEY (sha256, plugin_id)
);`);
  },
};

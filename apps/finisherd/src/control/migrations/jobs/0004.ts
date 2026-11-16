// jobs 0004 (6D Task 17 review S2): `host` keeps what a job's submitter left for the kind's own
// hooks (a matte job's caller: its actor and write guard, re-checked when `onSucceeded`
// commits), JSON. Never in a view, never sent to a worker, never set by a client. An older
// reader would ignore it and replay those hooks unguarded, so the chain's `minReaderVersion` is 4
// (`store.ts`). The fence is written when 0004 is first applied (the chain's metadata goes with
// its pending steps), so it holds from that first application on; a dev database created by the
// unlanded 7c12c847, which applied 0004 at minReaderVersion 1, must be recreated. Frozen once
// merged: never edit.
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

export const jobs0004: Migration = {
  n: 4,
  up: (db: DatabaseSync) => {
    db.exec("ALTER TABLE jobs ADD COLUMN host TEXT;");
  },
};

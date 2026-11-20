// Chain `reviews`, migration 0004 (#367): `reviews.sourceArchived`, internal to this server (not
// on the wire, not in `ReviewItem`). Set on a source's `merged` `branchReview` items whenever this
// server makes or observes an archive of the source (`observeArchived`: a merge's, a last writer's
// end, the sweep, `branch.set`, the runtime's), so the archive sweep (`reviews/sweep.ts`) never
// archives again a root a person restored after one. Every item already `merged` when the
// migration runs is stamped: the sweep covers merges from this version on.
// A format-3 reader ignores the column (its inserts name their columns, the default fills it) and
// reads every item as before, so `minReaderVersion` stays 3; what it misses is the stamp of the
// archives it observes, which is a control.db reset's residual (spec sub-project 5 §8.2).
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

export const reviews0004: Migration = {
  n: 4,
  up: (db: DatabaseSync) => {
    db.exec(`
      ALTER TABLE reviews ADD COLUMN sourceArchived INTEGER NOT NULL DEFAULT 0;
      UPDATE reviews SET sourceArchived = 1 WHERE kind = 'branchReview' AND state = 'merged';
    `);
  },
};

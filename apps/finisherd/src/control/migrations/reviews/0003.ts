// Chain `reviews`, migration 0003 (arch D42, #307): `reviews.author`, the record author
// (`agent:<role>:<sessionId>`) a `branchReview` item is one writer's review of, within a branch
// several sessions write; NULL is the whole branch (every item before it, a person's, a
// re-derived one, every `mergeConflict`). The open-pair index is recreated with the author, so
// a pair holds one open author-less item and one open item per author. A format-2 reader would
// read an author's item as the whole branch and merge every author's records with it: the chain
// registers `minReaderVersion: 3`.
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

export const reviews0003: Migration = {
  n: 3,
  up: (db: DatabaseSync) => {
    db.exec(`
      ALTER TABLE reviews ADD COLUMN author TEXT;
      DROP INDEX reviews_open_pair;
      CREATE UNIQUE INDEX reviews_open_pair ON reviews (projectId, kind, source, target, COALESCE(author, ''))
        WHERE kind IN ('branchReview', 'mergeConflict') AND state IN ('open', 'changesRequested');
    `);
  },
};

// catalog `core` 0003 (plan arch-schema9 Task 12, arch D40): the catalog's fingerprints become
// `fp2` (size and samples, no mtime). Frozen once merged: never edit, add the next step.
//
// - every `files.fp` that is not `fp2` (schema 8's `fp1`) is cleared, and its row goes back to
//   the probe stage: a present (or any other live) row as never probed (`probeVersion` NULL), a
//   `probeFailed` or `skipped` one as probed at version 0, so `pending` takes each once and the
//   pump refills them with `fp2` at its normal pace. A row that is not there to read (`missing`,
//   `offline`, …) is probed when a scan sees it again (`fp` NULL resets its version);
// - `fullHash` stays: a `blake3:` value names the bytes alone; `mtimeNs` stays the change hint;
// - stage rows keyed by an `fp1` name no file any more and are dropped (their outputs are
//   regenerated under the `fp2` key, plan arch-schema9 Task 14);
// - a breaking step (`minReaderVersion` 3): an older finisherd would write `fp1` again.
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../../../control/migrations.ts";

export const catalogCore0003: Migration = {
  n: 3,
  up: (db: DatabaseSync) => {
    db.exec(`
      UPDATE files SET fp = NULL,
        probeVersion = CASE WHEN state IN ('probeFailed', 'skipped') THEN 0 ELSE NULL END
        WHERE fp IS NOT NULL AND substr(fp, 1, 4) != 'fp2:';
      DELETE FROM stages WHERE substr(fp, 1, 4) != 'fp2:';
    `);
  },
};

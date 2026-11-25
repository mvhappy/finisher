// catalog `core` 0004 (#643): fingerprints are stored compactly (`core/fp-store.ts`).
// Frozen once merged: never edit, add the next step.
//
// - each `files.fp` and `stages.fp` that is `fp2:` and 64 lowercase hex becomes a 33-byte
//   BLOB, kind tag 0x02 then the digest; any other value stays text as it was. The columns
//   keep their declared type (TEXT affinity leaves a BLOB as it is), so no table is rebuilt;
// - `files_fp` and the `stages` key follow the column; readers answer the same text after;
// - a breaking step (`minReaderVersion` 4): an older finisherd would read the BLOBs as
//   fingerprints and write text ones beside them.
// The encoding is inlined, not imported, so this step never changes with `fp-store.ts`.
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../../../control/migrations.ts";

const stored = (x: string): string =>
  `CASE WHEN length(${x}) = 68 AND substr(${x}, 1, 4) = 'fp2:' AND NOT substr(${x}, 5) GLOB '*[^0-9a-f]*' ` +
  `THEN unhex('02' || substr(${x}, 5)) ELSE ${x} END`;

export const catalogCore0004: Migration = {
  n: 4,
  up: (db: DatabaseSync) => {
    db.exec(`
      UPDATE files SET fp = ${stored("fp")} WHERE typeof(fp) = 'text';
      UPDATE stages SET fp = ${stored("fp")} WHERE typeof(fp) = 'text';
    `);
  },
};

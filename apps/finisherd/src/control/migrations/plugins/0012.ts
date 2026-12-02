// plugins 0012 (8I Task 9, Decision 7; first-class spec §4.6 part 3): who disabled a plugin.
// `disabledBy` is `person` (a person's disable, the owner's switch, or a row a person never
// enabled), `advisory` (a signed `disable` advisory's revocation: the one host-made disable that
// keeps the plugin's blocking hooks failing closed) or `storeMissing` (the start disabled a row
// without guards whose store folder is gone: a plain record); NULL while the row is enabled.
// Existing rows: a registry row both revoked and disabled was disabled by an advisory (only a
// revocation sets both); every other disabled row reads `person`, so nothing that exists changes
// behaviour apart from those rows, whose guards hold again until a person acknowledges them.
// Frozen once merged: never edit.
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

export const plugins0012: Migration = {
  n: 12,
  up: (db: DatabaseSync) => {
    db.exec(`
      ALTER TABLE plugins ADD COLUMN disabledBy TEXT CHECK (disabledBy IN ('person', 'advisory', 'storeMissing'));
      UPDATE plugins SET disabledBy = 'advisory' WHERE enabled = 0 AND state = 'revoked' AND source = 'registry';
      UPDATE plugins SET disabledBy = 'person' WHERE enabled = 0 AND disabledBy IS NULL;
    `);
  },
};

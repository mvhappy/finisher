// agent 0023 (8I Task 8; plugins-first-class §4.6). Frozen once merged: never edit, add 0024. The
// column is additive, so `minReaderVersion` stays 22: an older server ignores it and applies no
// project's `finisher.customise.json` at all, which is the safe side.
//
// - `project_trust.customiseHash`: the hash of a trusted project's `finisher.customise.json` and
//   of the profile its `profile` key names (`customise/project-file.ts`; `none` when it had no
//   file), NULL while a person has not trusted it (the file then applies not at all). Kept beside
//   `rulesHash` and `promptsHash`, checked separately: trusting the rules alone, or remembering a
//   rule, leaves it as it was.
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

export const agent0023: Migration = {
  n: 23,
  up: (db: DatabaseSync) => {
    db.exec("ALTER TABLE project_trust ADD COLUMN customiseHash TEXT;");
  },
};

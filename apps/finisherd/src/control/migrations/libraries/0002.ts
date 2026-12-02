// libraries 0002 (8J Task 4 review, round 4, item iii; plugins-first-class §6.3 M5, "Decided
// (judge, 2026-11-30)"). Frozen once merged: never edit, add the next step.
// `libraries.stageEnablers`: who enabled each of the library's stages, JSON `{<stage>:
// "<kind>:<id>"}`, and under `""` who set the empty list that runs the default stages
// (`library/stage-enablers.ts`). A stage runs only while its enabler still reaches the library, as
// a triggered workflow runs with its enabler's rights at the time of each run (§3.9). Rows already
// here get `{}`: each stage then counts as its library's creator's (a person: `library.add` is
// human-only), the system's for a stage that runs no plugin code or a bundled plugin's default.
// The chain's `minReaderVersion` is 2: a reader at 1 would run every stage with no enabler bound.
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

export const libraries0002: Migration = {
  n: 2,
  up: (db: DatabaseSync) => {
    db.exec("ALTER TABLE libraries ADD COLUMN stageEnablers TEXT NOT NULL DEFAULT '{}';");
  },
};

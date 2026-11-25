// agent 0018 (#687 P2; spec §7.2, §7.3). Frozen once merged: never edit, add 0019.
// Adoption at trust: a person trusting a project adopts the allows of its `finisher.remembered.json`
// that other people remembered (`adopt.ts`), each as a record of this server like a `remember`'s.
// - `agent_remembered.origin`: `remember` (every record before this step, and an older server's) or
//   `adopt`; `adoptedBy`: who trusted it in (`<kind>:<id>`), null for a `remember`. An adopted
//   record's `approvalId` is `adopt:<trustedAt>` (the column is NOT NULL and no approval answered it).
// - `agent_adoption_declined`: the remembered lines a person declined on this server (`agent rules rm
//   <id>` of an adopted allow without `--project`): a trust never adopts that id with that command
//   again. A row goes once the file no longer holds the line (pruned with the records).
// Additive with defaults, so `minReaderVersion` stays 15 on purpose: an older server reading this
// database proves an adopted record as its own remember (it is one, in effect: this server's record
// of an allow a person trusted in), and ignores the declined table (it never adopts). Downgraded,
// such a server's `agent rules rm <id>` of an adopted record takes the line out of the file for
// everyone (it reads the record as its own remember), and 0017's residual for format 15/16 servers
// covers adopted records too.
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

export const agent0018: Migration = {
  n: 18,
  up: (db: DatabaseSync) => {
    db.exec(`
      ALTER TABLE agent_remembered ADD COLUMN origin TEXT NOT NULL DEFAULT 'remember' CHECK (origin IN ('remember', 'adopt'));
      ALTER TABLE agent_remembered ADD COLUMN adoptedBy TEXT;
      CREATE TABLE agent_adoption_declined (
        projectId TEXT NOT NULL, ruleId TEXT NOT NULL, command TEXT NOT NULL, by TEXT NOT NULL, at INTEGER NOT NULL,
        PRIMARY KEY (projectId, ruleId, command)) WITHOUT ROWID;
    `);
  },
};

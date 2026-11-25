// agent 0020 (#687 P5; spec §7.2, §7.3). Frozen once merged: never edit, add 0021.
// `agent_remembered.rootBinding`: for a record of a `${folder:<id>}` or `${library:<id>}` allow of
// `finisher.remembered.json` (an own remember's or an adopted one), sha256 of `kind \0 id \0
// root \0 rootKey` (and `\0 <volume key>` for a library) of the root's mapping on this server when it was
// written: a digest, no path (`agent/portable-roots.ts`). Such a record lifts only while the root's
// mapping here still has that binding. Null for every other record.
// Additive and nullable, so `minReaderVersion` stays 15 on purpose (as 0018): an older server
// reads no root line (it skips one as `invalid`), so a binding is never read where it would
// matter; its prune drops the records of those lines (they are not in what it read), and they lift
// nothing again here until the next trust adopts them, the residual P4 accepted for older servers.
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

export const agent0020: Migration = {
  n: 20,
  up: (db: DatabaseSync) => {
    db.exec("ALTER TABLE agent_remembered ADD COLUMN rootBinding TEXT;");
  },
};

// agent 0017 (#678 review; spec §7.2, §7.3). Frozen once merged: never edit, add 0018.
// `agent_remembered.file`: which project file a `project` record's rule is in, `rules`
// (`finisher.rules.json`: every record before this step, and an older server's remembers, which
// wrote that file) or `remembered` (`finisher.remembered.json`, #678). A record is proven only by
// a rule of its own file and pruned against that file alone, so a copy of a remembered line in the
// rules file, or a rules file that does not read, keeps no revoked allow alive. Additive with a
// default (an older server's insert is `rules`, which is what it wrote), so `minReaderVersion`
// stays 15 on purpose. The accepted residual: a server before #678 (agent format 15 or 16) reading
// this database proves without the `file` filter, so a `remembered` record could prove an
// identical id and command copied into `finisher.rules.json`, once a person trusts that file there
// (it takes a downgrade plus trusting the copied line).
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

export const agent0017: Migration = {
  n: 17,
  up: (db: DatabaseSync) => {
    db.exec(`ALTER TABLE agent_remembered ADD COLUMN file TEXT NOT NULL DEFAULT 'rules' CHECK (file IN ('rules', 'remembered'));`);
  },
};

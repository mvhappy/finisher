// agent 0022 (8J Task 4 review, finding 5; plugins-first-class §6.3 M5). Frozen once merged: never
// edit, add 0023.
// `agent_remembered.egressBinding`: for a record of an allow remembered from a card of
// `default.plugin-egress` (or any card of a call into a plugin that can send data out), the
// plugin and the egress it was approved for, JSON `{plugin, tokens}` (`egress-authorization.ts`
// `egressTokens`: `net:<origin>`, `secrets:<name>`). Such a record lifts a `where.pluginHolds` ask
// only for that plugin while its grants reach no more than those tokens (`rules.ts`
// `egressCovered`): an update that adds `net`, an origin or a secret asks again, as Task 2 resets
// the "agents may call this plugin unasked" tick. Null for every other record, which lifts no
// such ask. Additive and nullable, so `minReaderVersion` stays 15 on purpose (as 0020): an older
// server has no egress rule to lift.
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

export const agent0022: Migration = {
  n: 22,
  up: (db: DatabaseSync) => {
    db.exec("ALTER TABLE agent_remembered ADD COLUMN egressBinding TEXT;");
  },
};

// agent 0023 (8J Task 4 review, finding 5; plugins-first-class §6.3 M5). Frozen once merged: never
// edit, add 0024.
// `agent_remembered.egressBinding`: for a record of an allow remembered from a card of
// `default.plugin-egress` (or any card of a call into a plugin that can send data out), the
// plugin and the egress it was approved for, JSON `{plugin, version, tokens, tick}` (`tick`: the plugin's
// tick epoch then, plugins 0013; `version`: its version then, round 4) (`egress-authorization.ts`
// `egressTokens`: `net:<origin>`, `secrets(<mode>):<name>`). Such a record lifts a `where.pluginHolds`
// ask only for that plugin at that version while its grants reach exactly those tokens (`rules.ts`
// `egressCovered`): any update asks again, as Task 2 resets
// the "agents may call this plugin unasked" tick. Null for every other record, which lifts no
// such ask. The chain's `minReaderVersion` is 23 from this step (8J Task 4 review, round 2): a
// reader at 22 has no M5, so after a rollback it would run the agent jobs queued here (their
// decided plugin in `host.egress`, unchecked) and lift egress asks with any remembered allow;
// it refuses the database instead (`CONTROL_DB_TOO_NEW`). A record an older server wrote has a
// null binding, which lifts no egress ask here (fails closed).
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

export const agent0023: Migration = {
  n: 23,
  up: (db: DatabaseSync) => {
    db.exec("ALTER TABLE agent_remembered ADD COLUMN egressBinding TEXT;");
  },
};

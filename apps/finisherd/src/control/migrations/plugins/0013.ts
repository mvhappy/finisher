// plugins 0013 (8J Task 4 review, round 3; plugins-first-class §6.3 M5): `agentsEpoch`, the tick
// state "agents may call this plugin unasked" is in. A random token, new on every install and on
// every change of `agentsUnasked` (triggers, so every writer, an older server's too, renews it);
// an allow remembered from a card that asked `default.plugin-egress` is bound to the token it
// was given under (`agent/rules.ts` `egressCovered`), so ticking or clearing the tick since then
// leaves it lifting nothing. Rows already installed get a token here.
// Frozen once merged: never edit.
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

const TOKEN = "lower(hex(randomblob(16)))";

export const plugins0013: Migration = {
  n: 13,
  up: (db: DatabaseSync) => {
    db.exec(`ALTER TABLE plugins ADD COLUMN agentsEpoch TEXT;
UPDATE plugins SET agentsEpoch = ${TOKEN};
CREATE TRIGGER plugins_agents_epoch_insert AFTER INSERT ON plugins BEGIN
  UPDATE plugins SET agentsEpoch = ${TOKEN} WHERE id = NEW.id;
END;
CREATE TRIGGER plugins_agents_epoch_update AFTER UPDATE OF agentsUnasked ON plugins WHEN OLD.agentsUnasked IS NOT NEW.agentsUnasked BEGIN
  UPDATE plugins SET agentsEpoch = ${TOKEN} WHERE id = NEW.id;
END;`);
  },
};

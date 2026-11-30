// Chain `reviews`, migration 0005 (8J Task 5; plugins-first-class §3.2, §4.4): a policy's
// `autoMerge.roles` become qualified ids. Before it they held the bundled roles' local names, and
// the bundled role files take the ids they will have in `@finisher/agents` (8J plan Decision 7),
// so a bare `<name>` becomes `@finisher/agents:<name>`; an entry that is already qualified is kept.
// No critic is recorded: the gate then accepts none until a person records one (fail closed).
// A format-4 reader ignores `critics` and, where `roles` is absent, accepts any session whose role
// is named critic, so it must not read a migrated database: `minReaderVersion` is 5 from this
// step (`reviews/store.ts`), and such a reader refuses it (`CONTROL_DB_TOO_NEW`).
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

const PACK = "@finisher/agents";

export const reviews0005: Migration = {
  n: 5,
  up: (db: DatabaseSync) => {
    const rows = db.prepare("SELECT projectId, autoMerge FROM branch_policy").all() as Array<{ projectId: string; autoMerge: string }>;
    const put = db.prepare("UPDATE branch_policy SET autoMerge = ? WHERE projectId = ?");
    for (const r of rows) {
      const a = JSON.parse(r.autoMerge) as { roles?: unknown };
      if (!Array.isArray(a.roles)) continue;
      const roles = a.roles.map((x) => (typeof x === "string" && !x.includes(":") ? `${PACK}:${x}` : x));
      put.run(JSON.stringify({ ...a, roles }), r.projectId);
    }
  },
};

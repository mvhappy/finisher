// agent 0014 (plan 7H Task 6, Decision 12: the one 7H agent migration). Frozen once merged:
// never edit, add 0015. The column is additive, so `minReaderVersion` stays 8.
//
// - `sessions.eval`: an eval session's tag, `{runId, taskId, variant}` as JSON (ids and the
//   variant only, never text), set on `agent.session.start` by a `console` or `local` caller;
//   such a session's `trigger` (agent 0009) is `eval`. NULL for every other session.
// - An older server (formatVersion 8–13) may open a v14 database (the reader floor is 8): it
//   neither reads nor writes `eval`, so a session it journals is `trigger: user` (a child
//   `subagent`), never `eval`, and its sessions carry no tag. Only a v14 server marks evals.
import type { DatabaseSync } from "node:sqlite";
import type { Migration } from "../../migrations.ts";

export const agent0014: Migration = {
  n: 14,
  up: (db: DatabaseSync) => {
    db.exec("ALTER TABLE sessions ADD COLUMN eval TEXT;");
  },
};

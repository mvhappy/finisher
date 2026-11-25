// The `workspace_tombstones` rows (agent 0018; #731 (a)): a session whose row was removed
// (`agent.session.delete`, the retention sweep) by `(projectId, sessionId)`, with the time it
// ended. Written only in the transaction that removes the session's row (`TOMBSTONE_SQL`, run by
// `store-ledger.ts` `removeSessionRows`), so a removed row always leaves one; `workspace gc` reads
// them (a tombstoned folder is ended and never resumable) and drops one once its folder is gone.
import type { StatementSync } from "node:sqlite";
import type { ControlStore } from "../../control/db.ts";

/** The tombstone of session `?2`, from its row before the row goes (`?1`: now, for a row not ended). */
export const TOMBSTONE_SQL =
  "INSERT INTO workspace_tombstones (projectId, sessionId, endedAt) SELECT projectId, id, COALESCE(endedAt, ?) FROM sessions WHERE id = ? " +
  "ON CONFLICT (projectId, sessionId) DO UPDATE SET endedAt = excluded.endedAt";

const SQL = {
  get: "SELECT endedAt FROM workspace_tombstones WHERE projectId = ? AND sessionId = ?",
  list: "SELECT sessionId FROM workspace_tombstones WHERE projectId = ? ORDER BY sessionId",
  drop: "DELETE FROM workspace_tombstones WHERE projectId = ? AND sessionId = ?",
} as const;

export class Tombstones {
  readonly #s: Record<keyof typeof SQL, StatementSync>;

  constructor(cs: ControlStore) {
    this.#s = Object.fromEntries(Object.entries(SQL).map(([k, sql]) => [k, cs.db.prepare(sql)])) as Record<keyof typeof SQL, StatementSync>;
  }

  /** When the removed session ended; `undefined`: no tombstone. */
  get(projectId: string, sessionId: string): number | undefined {
    const r = this.#s.get.get(projectId, sessionId) as { endedAt: number } | undefined;
    return r === undefined ? undefined : Number(r.endedAt);
  }

  /** The project's tombstoned sessions. */
  list(projectId: string): string[] {
    return (this.#s.list.all(projectId) as Array<{ sessionId: string }>).map((r) => r.sessionId);
  }

  drop(projectId: string, sessionId: string): void {
    this.#s.drop.run(projectId, sessionId);
  }
}

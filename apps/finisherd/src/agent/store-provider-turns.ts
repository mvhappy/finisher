// The provider's own turns per run (plan 7E Task 13, Decision 18; agent migration 0021): Codex
// names each of its turns, and a rollback reverts the thread to one of them, so the run → turn
// map is durable (read back after a restart or an idle close), never kept in memory only.
//
// - `record` appends a turn to the run it started in (`ord`: its order in the run); a turn id
//   recorded already is left as it is (a repeated `turnStarted`).
// - `reverted` marks the turn `turnId` and every later one of the session (by run, then order)
//   in one statement. It is called only after the provider answered a revert with success, so a
//   failed revert marks nothing (7B's own rollback marks are not used for this: `rollback.ts`
//   marks every later run before it asks the provider, and keeps the marks when it fails).
import type { StatementSync } from "node:sqlite";
import type { ControlStore } from "../control/db.ts";

/** One provider turn of a session. */
export interface ProviderTurn {
  readonly runSeq: number;
  readonly ord: number;
  readonly turnId: string;
  readonly reverted: boolean;
}

export class SessionProviderTurns {
  readonly #s: Record<string, StatementSync>;

  constructor(cs: ControlStore) {
    const sql: Record<string, string> = {
      record:
        "INSERT OR IGNORE INTO run_provider_turns (sessionId, runSeq, ord, turnId) " +
        "SELECT ?, ?, COALESCE(MAX(ord) + 1, 0), ? FROM run_provider_turns WHERE sessionId = ? AND runSeq = ?",
      list: "SELECT runSeq, ord, turnId, reverted FROM run_provider_turns WHERE sessionId = ? ORDER BY runSeq, ord",
      reverted:
        "UPDATE run_provider_turns SET reverted = 1 WHERE sessionId = ? AND reverted = 0 AND (runSeq, ord) >= " +
        "(SELECT runSeq, ord FROM run_provider_turns WHERE sessionId = ? AND turnId = ?)",
    };
    this.#s = Object.fromEntries(Object.entries(sql).map(([k, v]) => [k, cs.db.prepare(v)]));
  }

  /** Records `turnId` as the next turn of run `runSeq`; false when it was recorded already. */
  record(sessionId: string, runSeq: number, turnId: string): boolean {
    return Number(this.#s.record!.run(sessionId, runSeq, turnId, sessionId, runSeq).changes) > 0;
  }

  /** The session's provider turns, by run, then order in the run. */
  list(sessionId: string): ProviderTurn[] {
    return (this.#s.list!.all(sessionId) as Array<{ runSeq: number; ord: number; turnId: string; reverted: number }>).map((r) => ({ runSeq: r.runSeq, ord: r.ord, turnId: r.turnId, reverted: r.reverted === 1 }));
  }

  /** Marks `turnId` and every later turn of the session reverted; how many it marked (0: no such turn). */
  reverted(sessionId: string, turnId: string): number {
    return Number(this.#s.reverted!.run(sessionId, sessionId, turnId).changes);
  }
}

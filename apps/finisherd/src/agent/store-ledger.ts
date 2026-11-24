// The row-level SQL of the agent store that needs nothing of `AgentStore`'s private state, split
// out of `store.ts` (7G Task 1, to keep it under the size limit): the `session_txs` ledger's
// purge, a session's product rows, and the outbox rows' decoding. Moves only; `AgentStore`
// keeps each method and calls these.

import { Effect } from "effect";
import type { ControlStore } from "../control/db.ts";
import type { OutboxEffect, OutboxItem } from "./store-rows.ts";

/**
 * Removes `session_txs` rows (owner decision: they outlive their session, so the outcome
 * tracker can attribute late merges): every row of a project that is removed, or of one
 * session by an explicit admin purge. Neither a session's delete nor its retention sweep does.
 * Answers how many rows went.
 */
export async function purgeTxRows(cs: ControlStore, of: { readonly projectId: string } | { readonly sessionId: string }): Promise<number> {
  const [column, value] = "projectId" in of ? ["projectId", of.projectId] : ["sessionId", of.sessionId];
  // Their outcomes first, while the rows still name them.
  await Effect.runPromise(
    cs.deleteInBatches(
      `DELETE FROM session_tx_outcomes WHERE seq IN (SELECT o.seq FROM session_tx_outcomes o JOIN session_txs t USING (txId) WHERE t.${column} = ? LIMIT ?)`,
      [value],
    ),
  );
  return Effect.runPromise(cs.deleteInBatches(`DELETE FROM session_txs WHERE txId IN (SELECT txId FROM session_txs WHERE ${column} = ? LIMIT ?)`, [value]));
}

/** A session's product state, its author's read cursors (agent 0016) too; its `session_txs` rows stay (`purgeTxRows`). */
export async function removeSessionRows(cs: ControlStore, sessionId: string): Promise<void> {
  await Effect.runPromise(cs.deleteInBatches("DELETE FROM nodes WHERE id IN (SELECT id FROM nodes WHERE sessionId = ? LIMIT ?)", [sessionId]));
  cs.tx(() => {
    const db = cs.db;
    db.prepare("DELETE FROM nodes WHERE sessionId = ?").run(sessionId);
    db.prepare("DELETE FROM read_cursors WHERE author IN (SELECT 'agent:' || role || ':' || id FROM sessions WHERE id = ?)").run(sessionId);
    for (const t of ["runs", "approvals", "budgets", "budget_carves", "session_state", "agent_rules", "agent_remembered"]) db.prepare(`DELETE FROM ${t} WHERE sessionId = ?`).run(sessionId);
    db.prepare("DELETE FROM sessions WHERE id = ?").run(sessionId);
  });
}

/** The outbox rows as items. */
export function outboxItems(rows: ReadonlyArray<{ id: number; sessionId: string; effect: string; at: number }>): OutboxItem[] {
  return rows.map((r) => ({ id: r.id, sessionId: r.sessionId, effect: JSON.parse(r.effect) as OutboxEffect, at: r.at }));
}

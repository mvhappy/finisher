// Rolling a Codex thread back (plan 7E Task 13, Decision 18; spec §4.2 "where offered", §5.3;
// Gitea issue #165). 7B's `agent.session.rollback` undoes the later runs' transactions, marks
// their nodes, then asks the provider (`ProviderSession.rollback(toRun)`); here that is
// `thread/revert {threadId, beforeTurnId}`, which drops `beforeTurnId` and every later turn of
// the thread ("doesn't change local files": Finisher's transactions were already undone).
//
// - **The turn** is the first recorded one, in run order, of the runs after `toRun` that is not
//   marked `reverted` (`run_provider_turns`, read from the store each time: durable across a
//   restart and an idle close; `toRun: 0` is the thread's first turn). A run's first Codex turn
//   is its own (a held steer's turn comes later in the same run; a native steer adds none).
// - **Marked only on success:** the runtime's rollback marks are not used (they are set before the
//   provider is asked and kept when it fails). Each turn from `beforeTurnId` on is marked
//   `reverted` only once `thread/revert` answered success; a failed revert marks nothing, so a
//   later rollback to the same or an earlier run reverts those turns then.
// - Nothing unreverted after `toRun`: no call. A failure is the rollback's answer (7B keeps the
//   conversation: `conversation: kept`); Codex refusing it (`threadRollbackFailed`) reads
//   `PROVIDER_UNAVAILABLE {reason: rollbackFailed, cause}`.
import type { FinError } from "@finisher/contracts";
import { Effect } from "effect";
import { finError } from "../../errors.ts";
import type { ProviderTurn } from "../store-provider-turns.ts";
import type { CodexRpc } from "./rpc.ts";

/** The store's provider turns (`AgentStore.providerTurns`). */
export interface ProviderTurns {
  list(sessionId: string): readonly ProviderTurn[];
  reverted(sessionId: string, turnId: string): number;
}

/** The turn a rollback to `toRun` reverts the thread before, or null when nothing is left to revert. */
export function revertTarget(turns: readonly ProviderTurn[], toRun: number): string | null {
  const later = turns.filter((t) => t.runSeq > toRun && !t.reverted);
  later.sort((a, b) => a.runSeq - b.runSeq || a.ord - b.ord);
  return later[0]?.turnId ?? null;
}

/**
 * Codex refused the revert (an error response: `threadRollbackFailed`, a turn it does not know).
 * The client keeps an error's code and message only (`rpc.ts`), so every refusal reads the same.
 */
const refused = (e: FinError): string | null => {
  const d = e.details as { reason?: unknown; rpcError?: { message?: unknown } } | null;
  return e.code === "PROVIDER_PROTOCOL" && d?.reason === "rpcError" ? String(d.rpcError?.message ?? "").slice(0, 200) : null;
};

/** Reverts `threadId` for a rollback to `toRun`, then marks the reverted turns (module docs). */
export function revertThread(o: { readonly rpc: Pick<CodexRpc, "request">; readonly sessionId: string; readonly threadId: string; readonly turns: ProviderTurns; readonly toRun: number }): Effect.Effect<void, FinError> {
  return Effect.suspend(() => {
    const before = revertTarget(o.turns.list(o.sessionId), o.toRun);
    if (before === null) return Effect.void;
    return o.rpc.request("thread/revert", { threadId: o.threadId, beforeTurnId: before }).pipe(
      Effect.mapError((e): FinError => {
        const why = refused(e);
        return why === null ? e : finError("PROVIDER_UNAVAILABLE", "Codex did not roll its thread back", { harness: "codex", reason: "rollbackFailed", cause: why }, "roll back again");
      }),
      Effect.andThen(Effect.sync(() => void o.turns.reverted(o.sessionId, before))),
    );
  });
}

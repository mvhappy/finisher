/**
 * The format-aware write (#317, arch D39, D49): a client's edit goes to `tx.commit` only when its
 * copy of the branch may write. `fin-wasm`'s `Session.writable()` answers that from the data it
 * read: a copy that skipped something a newer Finisher wrote (an unknown op or member of an
 * additive step) can follow but not edit, and is refused `NEWER_FORMAT {class: "additive",
 * sinceRev, schemaVersion, supported}` by its own core, before any frame is sent. Raw
 * `ClientRpc.txCommit` checks nothing; this is the entry point a client's edits use. The D50
 * pending-ops path (`Session.propose`) calls the same check.
 *
 * The tx is committed against the generation read with the current handle's snapshot.
 */
import type { CommittedTx } from "@finisher/core-types";
import { finError, type ClientRpc, type TxCommitParams } from "./rpc.ts";
import type { SessionHandle } from "./snapshot.ts";

/** A session handle that knows whether it may write (`fin-wasm`'s `Session`). */
export interface WritableHandle extends SessionHandle {
  /** Throws the `FinErrorLike` that refuses a write (`NEWER_FORMAT`); returns when it may. */
  writable(): void;
}

/** Commits `tx` to `projectId` through `rpc`, after `session`'s current handle allows it. */
export async function commitGuarded(
  session: { current(): WritableHandle },
  rpc: Pick<ClientRpc, "txCommit">,
  params: Pick<TxCommitParams, "projectId" | "tx">,
): Promise<CommittedTx> {
  const handle = session.current();
  handle.writable();
  if (handle.generation === undefined) {
    throw finError("INVALID_FORMAT", "the session's snapshot had no generation; tx.commit needs one (protocol 2)", {}, "use a server that speaks protocol 2");
  }
  const generation = JSON.parse(handle.generation) as TxCommitParams["generation"];
  return rpc.txCommit({ projectId: params.projectId, tx: params.tx, generation });
}

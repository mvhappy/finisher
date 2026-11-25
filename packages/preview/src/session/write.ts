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
 *
 * A client one model step ahead of its server (#720): `writable()` refuses `SERVER_TOO_OLD` when
 * the server is below the client's reader floor (a breaking step ahead). Above it, a server built
 * before #720's write path refuses the client's newer stamp with `SCHEMA_VERSION {expected}`,
 * `expected` its own version: below the tx's `schemaVersion`, that refusal is the same final
 * `SERVER_TOO_OLD {serverSchema, clientSchema}`. Final for the copy (the current handle): its later
 * writes are refused with it before anything is sent; nothing is retried or re-snapshotted. A copy
 * read again (a reconnect, after the server's update) asks the server afresh.
 *
 * A server at or above the client's floor that runs #720's write path (owner ruling, option 1):
 * the tx at the client's version goes with the client's floor (`tx.minSchemaVersion`, from the
 * handle's `sendFloor`, set only while the served snapshot says the server is behind). The server
 * reads it strictly and commits it at its own version, or refuses that one edit `EDIT_TOO_NEW
 * {serverSchema, clientSchema, op?, key?}`: per edit, passed through as it came, the copy stays
 * writable and the next edit is sent. Only `SERVER_TOO_OLD` (and the `SCHEMA_VERSION` mapped to it)
 * is final.
 */
import type { CommittedTx } from "@finisher/core-types";
import { finError, isFinError, type ClientRpc, type FinErrorLike, type TxCommitParams } from "./rpc.ts";
import type { SessionHandle } from "./snapshot.ts";

/** A session handle that knows whether it may write (`fin-wasm`'s `Session`). */
export interface WritableHandle extends SessionHandle {
  /** Throws the `FinErrorLike` that refuses a write (`NEWER_FORMAT`); returns when it may. */
  writable(): void;
  /** The floor to send as `tx.minSchemaVersion` beside a tx at `schemaVersion`, when the server is
   * behind the client (#720); `undefined` otherwise. Absent from a build before #720. */
  sendFloor?(schemaVersion: number): number | undefined;
}

/** Commits `tx` to `projectId` through `rpc`, after `session`'s current handle allows it. */
export async function commitGuarded(
  session: { current(): WritableHandle },
  rpc: Pick<ClientRpc, "txCommit">,
  params: Pick<TxCommitParams, "projectId" | "tx">,
): Promise<CommittedTx> {
  const handle = session.current();
  const final = tooOld.get(handle);
  if (final !== undefined) throw final;
  handle.writable();
  if (handle.generation === undefined) {
    throw finError("INVALID_FORMAT", "the session's snapshot had no generation; tx.commit needs one (protocol 2)", {}, "use a server that speaks protocol 2");
  }
  const generation = JSON.parse(handle.generation) as TxCommitParams["generation"];
  const own = (params.tx as { schemaVersion?: unknown } | null)?.schemaVersion;
  const floor = typeof own === "number" ? handle.sendFloor?.(own) : undefined;
  const tx = floor === undefined ? params.tx : ({ ...(params.tx as object), minSchemaVersion: floor } as TxCommitParams["tx"]);
  try {
    return await rpc.txCommit({ projectId: params.projectId, tx, generation });
  } catch (e) {
    const mapped = serverTooOld(e, own);
    if (mapped === undefined) throw e;
    tooOld.set(handle, mapped);
    throw mapped;
  }
}

/** The final `SERVER_TOO_OLD` of each handle (a copy read from one snapshot) that met one. */
const tooOld = new WeakMap<object, FinErrorLike>();

/** `SERVER_TOO_OLD` for a server's `SCHEMA_VERSION` refusal whose `expected` is below `own`. */
function serverTooOld(e: unknown, own: unknown): FinErrorLike | undefined {
  if (!isFinError(e) || e.code !== "SCHEMA_VERSION" || typeof own !== "number") return undefined;
  const expected = (e.details as { expected?: unknown } | undefined)?.expected;
  if (typeof expected !== "number" || !Number.isInteger(expected) || expected >= own) return undefined;
  return finError(
    "SERVER_TOO_OLD",
    `the server runs Finisher model ${expected}, which cannot read edits of model ${own}: this copy can follow but not edit`,
    { serverSchema: expected, clientSchema: own },
    `update the server to model schema ${own}`,
  );
}

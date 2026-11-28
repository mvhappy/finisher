// A person's revert of an automatic refresh (`fin asset refresh <asset> --undo`, owner,
// 2026-11-28; `refresh-undo.ts` writes it): what names one, and the registry's guard that only
// the server writes one (6E Task 29; spec 6 §31.2). A revert is a record by that person of the
// one `asset.update` that takes the refresh back, txId `refresh-undo-<ulid>.<asset>.<refresh
// txId>`; the registry refuses that txId from any other caller (`reservedTxId`).
import type { FinError } from "@finisher/contracts";
import type { CommittedTx } from "@finisher/core-types";
import { isReservedAuthor } from "../chain/client-via.ts";
import { finError } from "../errors.ts";

interface OpJson {
  readonly op?: unknown;
  readonly id?: unknown;
  readonly fingerprint?: unknown;
}

/** The `asset.update` ops of a record: asset id and the fingerprint it names. */
export function assetUpdates(c: Pick<CommittedTx, "tx">): Array<{ asset: string; fingerprint?: string }> {
  const out: Array<{ asset: string; fingerprint?: string }> = [];
  for (const op of c.tx.ops as unknown as OpJson[]) {
    if (op?.op !== "asset.update" || typeof op.id !== "string") continue;
    out.push(typeof op.fingerprint === "string" ? { asset: op.id, fingerprint: op.fingerprint } : { asset: op.id });
  }
  return out;
}

/**
 * The assets a record creates: each `asset.add` that allocates its id (a placeholder, by its
 * binding). One with a literal id puts a removed asset back (a removal's inverse, in an undo, redo
 * or revert, or a merge's or pick's copy of one, which copies ops as they are); a client names a
 * new entity only by a placeholder (fin-core's `Bindings::create`).
 */
export function assetAdds(c: Pick<CommittedTx, "tx" | "bindings">): string[] {
  const out: string[] = [];
  for (const op of c.tx.ops as unknown as OpJson[]) {
    if (op?.op !== "asset.add" || typeof op.id !== "string" || !op.id.startsWith("$")) continue;
    const id = c.bindings?.[op.id];
    if (id !== undefined) out.push(id);
  }
  return out;
}

/** The txId prefix of a person's revert of a refresh (`fin asset refresh --undo`): `refresh-undo-<ulid>.<asset>.<txId>`. */
export const REFRESH_UNDO_PREFIX = "refresh-undo-";

/** The txId of a person's revert of refresh `txId` of `asset` (a new one each time: a txId names one record; an asset id holds no dot). */
export const revertTxId = (unique: string, asset: string, txId: string): string => `${REFRESH_UNDO_PREFIX}${unique}.${asset}.${txId}`;

/** A person's revert of a refresh: the refresh's txId and the asset it reverts. */
export interface Revert {
  readonly refresh: string;
  readonly asset: string;
}

/** The refresh and asset a revert's txId names (`refresh-undo-<ulid>.<asset>.<txId>`), if it is one; the txId alone says no more. */
export function revertTxIdOf(txId: string): Revert | undefined {
  if (!txId.startsWith(REFRESH_UNDO_PREFIX)) return undefined;
  const [unique, asset, ...refresh] = txId.slice(REFRESH_UNDO_PREFIX.length).split(".");
  return unique === undefined || asset === undefined || asset === "" || refresh.length === 0 || refresh.join(".") === "" ? undefined : { refresh: refresh.join("."), asset };
}

/**
 * The refresh a person's revert record takes back, if it is one: an edit by a person (no reserved
 * author kind: an agent, MCP client or plugin never writes one) under the revert's txId, which only
 * the server writes (`reservedTxId` refuses it from any other caller), of the one `asset.update`
 * `refresh-undo.ts` writes, of the asset the txId names. The caller binds `asset` to the refresh's own.
 */
export function revertedBy(c: Pick<CommittedTx, "link" | "tx">): Revert | undefined {
  if ((c.link !== undefined && c.link.kind !== "edit") || isReservedAuthor(c.tx.author) || c.tx.ops.length !== 1) return undefined;
  const r = revertTxIdOf(c.tx.txId);
  const [u] = assetUpdates(c);
  return r === undefined || u === undefined || u.asset !== r.asset ? undefined : r;
}

/** The requests `refresh-undo.ts` minted: the only ones a revert's txId may name. */
const minted = new WeakSet<object>();

/** `tx`, a person's revert the server writes (`refresh-undo.ts`): the registry lets its txId through. */
export function serverRevert<T extends object>(tx: T): T {
  minted.add(tx);
  return tx;
}

/**
 * The registry's refusal of a caller's txId under a revert's prefix (`INVALID_OP {path: txId,
 * reason: reserved}`, as the native boundary refuses `stack`), for any commit, dry too (a client's
 * `tx.commit`, `asset.reprobe`, a plugin's), and any history write: only a request
 * `refresh-undo.ts` minted (`serverRevert`) may name one. Undefined for any other request.
 */
export function reservedTxId(request: unknown): FinError | undefined {
  const txId = (request as { txId?: unknown } | null)?.txId;
  if (typeof txId !== "string" || !txId.startsWith(REFRESH_UNDO_PREFIX) || minted.has(request as object)) return undefined;
  return finError("INVALID_OP", `a transaction's txId may not start with ${REFRESH_UNDO_PREFIX}`, { path: "txId", field: "txId", reason: "reserved", txId }, "write under a txId of your own; a person undoes a refresh with fin asset refresh <asset> --undo");
}

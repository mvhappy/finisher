// A client never sends `Tx.via` (spec §3.8): only the plugin host, which commits through the
// project registry and not through an RPC, attributes a transaction to a plugin. Nor `Tx.stack`
// or `Tx.subject` (arch D44, D53): only server code says which undo stack a record acts on (a
// rollback, through the registry) or which person wrote it; the native boundary refuses a tx
// naming either.

const without = (o: unknown, keys: ReadonlyArray<string>): unknown => {
  if (o === null || typeof o !== "object" || Array.isArray(o) || !keys.some((k) => Object.hasOwn(o, k))) return o;
  const rest = { ...(o as Record<string, unknown>) };
  for (const k of keys) delete rest[k];
  return rest;
};

/** `tx` without `via`, `stack` or `subject` (any value, even `null`); anything that is not an object is kept. */
export const withoutVia = (tx: unknown): unknown => without(tx, ["via", "stack", "subject"]);

/**
 * A `tx.commit` payload whose `tx` has none of the server's members; an undo or redo payload
 * without `stack` (the store's `HistoryReq.stack`); every other call's payload as it is.
 */
export const withoutClientVia = (tag: string, payload: unknown): unknown => {
  if (payload === null || typeof payload !== "object" || Array.isArray(payload)) return payload;
  if (tag === "history.undo" || tag === "history.redo") return without(payload, ["stack"]);
  if (tag !== "tx.commit") return payload;
  const p = payload as Record<string, unknown>;
  const tx = withoutVia(p.tx);
  return tx === p.tx ? p : { ...p, tx };
};

/**
 * The author kinds whose undo stacks are their own (`<kind>:<rest>`): fin-core's
 * `RESERVED_AUTHOR_KINDS` (`history/stack_key.rs`; a test checks the two agree). Every author
 * the server stamps or chooses for a non-person has one of them; a person's client never sends one.
 */
export const RESERVED_AUTHOR_KINDS: ReadonlyArray<string> = ["agent", "mcp", "plugin", "policy", "system"];

/** Whether `author` has a reserved kind prefix: fin-core's `is_reserved_author`. */
export function isReservedAuthor(author: string): boolean {
  const colon = author.indexOf(":");
  return colon >= 0 && RESERVED_AUTHOR_KINDS.includes(author.slice(0, colon));
}

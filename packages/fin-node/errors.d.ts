// The error every fin-node call rejects or throws with (`toFinError` in `native.js`). Types only.

/** A rejected fin-node call: `message` is the core message; `code` is a stable SCREAMING_SNAKE code. */
export interface FinNodeError extends Error {
  code: string;
  details: Record<string, unknown>;
  fix: string | undefined;
  /** Always `true`: the code comes from fin-core/fin-store (not Node or SQLite). */
  finNode: true;
}

// Remote ingest's staging file and its resumable hash (plan 2026-11-28-remote-ingest Task 2) over
// crates/fin-node/src/ingest/; types in `ingest.d.ts`.
import { call, native, toFinError } from "./native.js";

/** A chunk call's promise; a refusal the binding throws at once (`INGEST_BUSY`) rejects it. */
function started(begin) {
  try {
    return call(begin());
  } catch (e) {
    return Promise.reject(toFinError(e));
  }
}

/** Creates the private staging file of an upload; see `ingest.d.ts`. */
export function ingestOpen(dir, sessionId, bytes) {
  return call(native.ingestOpen(dir, sessionId, bytes));
}

/** The session's one chunk writer; see `ingest.d.ts`. */
export async function ingestWrite(sessionId, offset, len, chunkHash) {
  const chunk = await call(native.ingestWrite(sessionId, offset, len, chunkHash));
  return {
    push: (piece) => started(() => chunk.push(piece)),
    end: () => started(() => chunk.end()),
    abort: () => started(() => chunk.abort()),
  };
}

/** Reopens a session's staging file at its committed offset; see `ingest.d.ts`. */
export function ingestResume(dir, sessionId, bytes, offset) {
  return call(native.ingestResume(dir, sessionId, bytes, offset));
}

/** Ends a session and removes its staging; see `ingest.d.ts`. */
export function ingestDiscard(dir, sessionId) {
  return call(native.ingestDiscard(dir, sessionId));
}

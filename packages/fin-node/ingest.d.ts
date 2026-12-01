/**
 * The one chunk of an upload being written (`ingestWrite`): its body streams to the staging file
 * piece by piece, so no chunk is held whole in memory. One call at a time (a second is
 * `INGEST_BUSY {session}`); after `end` or `abort`, or a refused `push`, it takes nothing more
 * (`INVALID_REQUEST`).
 */
export interface IngestChunk {
  /**
   * A piece is at most 1 MiB (`INVALID_REQUEST {reason: pieceTooLarge}`, refused uncopied, ending
   * the chunk). The call is reserved before the piece is copied, so a second call before this one
   * settles is `INGEST_BUSY` at once.
   *
   * Writes the next piece of the body at its offset. At offset 0 the chunk's first 512 bytes
   * (all of a shorter chunk) are sniffed before anything is written. Rejects, ending the chunk
   * with the file cut back to the committed offset: `INVALID_REQUEST` (more bytes than
   * declared), `ASSET_TYPE_UNSUPPORTED {detected?}` (a type the probe does not add),
   * `IO_ERROR {op, reason}` (a failed write, which poisons the session; `{op: truncate,
   * problem}` when the cut back failed too, which also poisons it).
   */
  push(piece: Buffer): Promise<void>;
  /**
   * Ends the chunk: exactly its declared length came and hashes to its chunk hash; the file is
   * synced and the new committed offset is returned. Rejects, with the file cut back and nothing
   * advanced: `INVALID_REQUEST` (a short body), `INGEST_CHUNK_HASH {offset}`, `IO_ERROR` (a failed
   * sync or cut back, which poisons the session).
   */
  end(): Promise<number>;
  /**
   * Ends the chunk without committing it: the file is cut back to the committed offset. Rejects
   * `IO_ERROR {op: truncate}` when that fails (the session is then poisoned). A chunk the JS side
   * drops unended is cut back off the JS thread, on one cleanup worker.
   */
  abort(): Promise<void>;
}

/**
 * Creates `<dir>/<sessionId>/data` for an upload of `bytes` (1 to 2^53) bytes: the folder
 * exclusively and the file exclusively in it, neither through a link, owner-only (0700 and 0600;
 * a protected owner-only DACL on Windows), whatever the umask. `dir` must not be a link (trailing
 * separators are dropped first; a `dir` ending in `.` or `..` is refused) and must be this user's
 * and owner-only (no group or other bit; an owner-only DACL on Windows).
 * `sessionId` is 1 to 64 of `[a-z0-9_-]` (the server's canonical ids). Rejects `INVALID_REQUEST`
 * (`{reason: otherStagingRoot}`: the id is open here under another `dir`), `ALREADY_EXISTS
 * {path}` (a session folder already there, or the id open here and idle), `INGEST_BUSY` (a call
 * on the id is running), `SERVER_DATA_UNSAFE {path, problems}` (a link, a non-folder, a root
 * others can enter), `IO_ERROR`. A failed open removes what it made.
 */
export declare function ingestOpen(dir: string, sessionId: string, bytes: number): Promise<void>;

/**
 * The session's one chunk `[offset, offset + len)` hashing to `chunkHash` (`blake3:` and 64
 * lower-case hex digits). Rejects `INGEST_NOT_FOUND {session}` (not open in this process: call
 * `ingestResume` after a restart), `INGEST_BUSY {session}` (a chunk or call has it),
 * `INGEST_OFFSET {expected}` (not the committed offset), `INVALID_REQUEST` (a bad hash, an empty
 * chunk, one past the declared size, or a first chunk shorter than min(512, bytes):
 * `{reason: firstChunkShort}`), `IO_ERROR {reason: poisoned}` (a file operation on the session
 * failed: it takes only `ingestDiscard`).
 */
export declare function ingestWrite(sessionId: string, offset: number, len: number, chunkHash: string): Promise<IngestChunk>;

/**
 * Sets `sessionId` at the committed `offset` (after a restart the staging file is reopened
 * first: no-follow, a regular file with one link): what lies past `offset` is cut and synced,
 * `[0, offset)` is rehashed from the file, and only then do the offset and hash change; resolves
 * to `offset`. A session open here must be under the same `dir`. Rejects `INGEST_OFFSET
 * {expected}` (less is staged; nothing changed), `INGEST_NOT_FOUND {session}` (nothing staged),
 * `INGEST_BUSY`, `SERVER_DATA_UNSAFE`, `INVALID_REQUEST` (`offset` past `bytes`), `IO_ERROR` (a
 * failed cut, sync or rehash, which poisons the session; `{reason: poisoned}` for a poisoned one).
 */
export declare function ingestResume(dir: string, sessionId: string, bytes: number, offset: number): Promise<number>;

/**
 * Ends `sessionId` in this process and removes `data` and its folder by name, never following a
 * link (a link at the session's name is removed itself); gone already counts as done, so it
 * resolves when nothing is there. The session is held until the folder is gone, so no resume
 * reopens it meanwhile. Takes a poisoned session too. A failure (`IO_ERROR`, e.g. a folder not
 * empty; on Windows also `SERVER_DATA_UNSAFE` for a `data` that is not one plain file) leaves the
 * session poisoned and discard-pending; a retry repeats the removals. Rejects `INGEST_BUSY` while
 * another call has it, `INVALID_REQUEST {reason: otherStagingRoot}` for a session open here under
 * another `dir`.
 */
export declare function ingestDiscard(dir: string, sessionId: string): Promise<void>;

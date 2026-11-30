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
   * `IO_ERROR {op, reason}` (`{op: truncate, problem}` when the cut back failed too: the session
   * is then dirty until its next chunk or resume cuts it).
   */
  push(piece: Buffer): Promise<void>;
  /**
   * Ends the chunk: exactly its declared length came and hashes to its chunk hash; the file is
   * synced and the new committed offset is returned. Rejects, with the file cut back and nothing
   * advanced: `INVALID_REQUEST` (a short body), `INGEST_CHUNK_HASH {offset}`, `IO_ERROR`.
   */
  end(): Promise<number>;
  /**
   * Ends the chunk without committing it: the file is cut back to the committed offset. Rejects
   * `IO_ERROR {op: truncate}` when that fails (the session is then dirty). A chunk the JS side
   * drops unended is cut back off the JS thread, on one cleanup worker.
   */
  abort(): Promise<void>;
}

/**
 * Creates `<dir>/<sessionId>/data` for an upload of `bytes` (1 to 2^53) bytes: the folder
 * exclusively and the file exclusively in it, neither through a link, owner-only (0700 and 0600;
 * a protected owner-only DACL on Windows), whatever the umask; `dir` itself must not be a link
 * (trailing separators are dropped first; a `dir` ending in `.` or `..` is refused).
 * `sessionId` is 1 to 64 of `[a-z0-9_-]` (the server's canonical ids). Rejects `INVALID_REQUEST`
 * (`{reason: otherStagingRoot}`: the id is open here under another `dir`), `ALREADY_EXISTS
 * {path}` (a session folder already there, or the id open here and idle), `INGEST_BUSY` (a call
 * on the id is running), `SERVER_DATA_UNSAFE {path, problems}` (a link, a non-folder, another
 * owner, a second link), `IO_ERROR`. A session folder whose file could not be made is removed.
 */
export declare function ingestOpen(dir: string, sessionId: string, bytes: number): Promise<void>;

/**
 * The session's one chunk `[offset, offset + len)` hashing to `chunkHash` (`blake3:` and 64
 * lower-case hex digits). Rejects `INGEST_NOT_FOUND {session}` (not open in this process: call
 * `ingestResume` after a restart), `INGEST_BUSY {session}` (a chunk or call has it),
 * `INGEST_OFFSET {expected}` (not the committed offset), `INVALID_REQUEST` (a bad hash, an empty
 * chunk, one past the declared size, or a first chunk shorter than min(512, bytes):
 * `{reason: firstChunkShort}`), `IO_ERROR {op: truncate}` (a dirty tail that cannot be cut).
 */
export declare function ingestWrite(sessionId: string, offset: number, len: number, chunkHash: string): Promise<IngestChunk>;

/**
 * Reopens the staging file of `sessionId` (checked as `ingestOpen` makes it) at the committed
 * `offset`: the whole-file hash is rebuilt from `[0, offset)`, read before anything staged past
 * it is cut; resolves to `offset`. A session open here must be under the same `dir`, and resumes
 * no further than it committed (bytes a failed cut back left are never adopted). Rejects
 * `INGEST_OFFSET {expected}` (less is staged or committed; nothing changed),
 * `INGEST_NOT_FOUND {session}` (nothing staged), `INGEST_BUSY`, `SERVER_DATA_UNSAFE`,
 * `INVALID_REQUEST` (`offset` past `bytes`), `IO_ERROR`.
 */
export declare function ingestResume(dir: string, sessionId: string, bytes: number, offset: number): Promise<number>;

/**
 * Ends `sessionId` in this process and removes its staging folder (a link there is removed,
 * never followed); resolves when nothing is there. The session is held until the folder is gone,
 * so no resume reopens it meanwhile. The folder and its `data` are checked as `ingestResume`
 * checks them before anything is deleted. Rejects `INGEST_BUSY` while another call has it,
 * `INVALID_REQUEST {reason: otherStagingRoot}` for a session open here under another `dir`,
 * `SERVER_DATA_UNSAFE {path, problems}` (a second link or a folder at `data`, another owner, an
 * open mode or DACL: nothing is deleted), `IO_ERROR`.
 */
export declare function ingestDiscard(dir: string, sessionId: string): Promise<void>;

/**
 * @internal Test builds only: while `closed`, each push's task waits on the pool (at most 10 s)
 * with its reservation held, before it touches its chunk.
 */
export declare function ingestPushGateForTest(closed: boolean): void;

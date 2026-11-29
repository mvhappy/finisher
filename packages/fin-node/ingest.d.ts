/**
 * The one chunk of an upload being written (`ingestWrite`): its body streams to the staging file
 * piece by piece, so no chunk is held whole in memory. One call at a time (a second is
 * `INGEST_BUSY {session}`); after `end` or `abort`, or a refused `push`, it takes nothing more
 * (`INVALID_REQUEST`).
 */
export interface IngestChunk {
  /**
   * Writes the next piece of the body at its offset. At offset 0 the chunk's first 512 bytes
   * (all of a shorter chunk) are sniffed before anything is written. Rejects, ending the chunk
   * with the file cut back to the committed offset: `INVALID_REQUEST` (more bytes than
   * declared), `ASSET_TYPE_UNSUPPORTED {detected?}` (a type the probe does not add),
   * `IO_ERROR {op, reason}`.
   */
  push(piece: Buffer): Promise<void>;
  /**
   * Ends the chunk: exactly its declared length came and hashes to its chunk hash; the file is
   * synced and the new committed offset is returned. Rejects, with the file cut back and nothing
   * advanced: `INVALID_REQUEST` (a short body), `INGEST_CHUNK_HASH {offset}`, `IO_ERROR`.
   */
  end(): Promise<number>;
  /** Ends the chunk without committing it: the file is cut back to the committed offset. */
  abort(): Promise<void>;
}

/**
 * Creates `<dir>/<sessionId>/data` for an upload of `bytes` (1 to 2^53) bytes: the folder
 * exclusively and the file exclusively in it, neither through a link, owner-only (0700 and 0600;
 * a protected owner-only DACL on Windows). `sessionId` is 1 to 64 of `[A-Za-z0-9_-]`. Rejects
 * `INVALID_REQUEST`, `ALREADY_EXISTS {path}` (a session folder already there, or the id open
 * here), `SERVER_DATA_UNSAFE {path, problems}` (a link, a non-folder, another owner),
 * `IO_ERROR`.
 */
export declare function ingestOpen(dir: string, sessionId: string, bytes: number): Promise<void>;

/**
 * The session's one chunk `[offset, offset + len)` hashing to `chunkHash` (`blake3:` and 64
 * lower-case hex digits). Rejects `INGEST_NOT_FOUND {session}` (not open in this process: call
 * `ingestResume` after a restart), `INGEST_BUSY {session}` (a chunk or call has it),
 * `INGEST_OFFSET {expected}` (not the committed offset), `INVALID_REQUEST` (a bad hash, an empty
 * chunk or one past the declared size).
 */
export declare function ingestWrite(sessionId: string, offset: number, len: number, chunkHash: string): Promise<IngestChunk>;

/**
 * Reopens the staging file of `sessionId` (checked as `ingestOpen` makes it) at the committed
 * `offset`: anything staged past it is cut and the whole-file hash is rebuilt from `[0, offset)`;
 * resolves to `offset`. Rejects `INGEST_OFFSET {expected}` (less is staged; nothing changed),
 * `INGEST_NOT_FOUND {session}` (nothing staged), `INGEST_BUSY`, `SERVER_DATA_UNSAFE`,
 * `INVALID_REQUEST` (`offset` past `bytes`), `IO_ERROR`.
 */
export declare function ingestResume(dir: string, sessionId: string, bytes: number, offset: number): Promise<number>;

/**
 * Ends `sessionId` in this process and removes its staging folder (a link there is removed,
 * never followed); resolves when nothing is there. Rejects `INGEST_BUSY` while a chunk has it.
 */
export declare function ingestDiscard(dir: string, sessionId: string): Promise<void>;

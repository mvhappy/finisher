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

/** A folder's identity as a bigint `fs.stat` reports it, recorded at begin. */
export interface IngestRootIdentity {
  dev: bigint;
  ino: bigint;
}

/** What `ingestFinish` places. */
export interface IngestFinishRequest {
  /** The staging root the session was opened under. */
  dir: string;
  sessionId: string;
  /** The declared content hash, `blake3:` and 64 lower-case hex digits. */
  expected: string;
  /** The project folder, canonical, and its identity recorded at begin. */
  projectRoot: string;
  rootIdentity: IngestRootIdentity;
  /** The client's file name (the asset's display name). */
  name: string;
  /** `.~fin-<ulid>.tmp` (26 Crockford base-32 digits), recorded in the session row first. */
  tempName: string;
}

/** What `ingestFinish` placed. */
export interface IngestPlaced {
  /** The file's name in `sources/`, as on disk. */
  name: string;
  /** `false`: the same bytes were already there under that name. */
  created: boolean;
  /** `fp2:…` of the placed file. */
  fingerprint: string;
  /** `blake3:…`. */
  contentHash: string;
  bytes: number;
  /** The staging file was moved (same volume), not copied. */
  moved: boolean;
  /** The placed file's mtime (ns since the epoch), device and file id, decimal: read from the handle it was placed through, never by path. */
  mtimeNs: string;
  dev: string;
  ino: string;
}

/**
 * Places the session's whole upload write-once beneath `<projectRoot>/sources/` (plan
 * 2026-11-28-remote-ingest Task 3). The session is held throughout. Its whole BLAKE3 must equal
 * `expected` (`INGEST_HASH_MISMATCH {expected, actual}`: the session stays open with its staging,
 * for `ingestDiscard`). Its first bytes decide its kind (`ASSET_TYPE_UNSUPPORTED {detected?}`;
 * `ASSET_TOO_LARGE {size, max, kind}` over the table's linked limit: none for media and images,
 * 16 MiB for SVG and Lottie). The project root, opened without following a link, must still be
 * `rootIdentity`, and `sources` is reached or made relative to its handle, never through a link
 * (`INGEST_PLACE_REFUSED {reason: rootMoved | symlink | notAFolder}`); these refusals leave the
 * session open with its staging. Then the staging file becomes `tempName` in `sources` (moved by
 * rename on the same volume, else copied) and is placed as `<stem>-<blake3:16>.<ext>` without
 * replacing, relative to the folder's handle; a name holding the same bytes is reused (`created:
 * false`), other bytes send it to `<stem>-<blake3:64>.<ext>`, and that one held by other bytes
 * too is `INGEST_PLACE_REFUSED {reason: name}`. A failure from the move on removes the temporary
 * and poisons the session (only `ingestDiscard` is taken). Placed, the session ends and its
 * staging folder is removed. Also rejects `INVALID_REQUEST` (a bad hash, root identity or
 * `tempName`), `INGEST_NOT_FOUND`, `INGEST_BUSY`, `INGEST_OFFSET {expected}` (not all bytes are
 * committed), `IO_ERROR {reason: poisoned}`, `SERVER_DATA_UNSAFE`, `IO_ERROR`.
 */
export declare function ingestFinish(request: IngestFinishRequest): Promise<IngestPlaced>;

/** What `ingestFinishFromTemp` asks for: a `placing` session's row after a restart. */
export interface IngestLeftRequest {
  /** The project folder, canonical, and its identity recorded at begin. */
  projectRoot: string;
  rootIdentity: IngestRootIdentity;
  /** The declared content hash, `blake3:` and 64 lower-case hex digits. */
  expected: string;
  /** The client's file name. */
  name: string;
  /** The `tempName` recorded in the session row before the finish moved the staging file. */
  tempName: string;
}

/**
 * Places what a finish cut off after its same-volume move left in `<projectRoot>/sources/` (plan
 * 2026-11-28-remote-ingest Task 7): the temporary `tempName`, opened through the folder's handle
 * (never through a link, `sources` never made), whose whole BLAKE3 must be `expected`
 * (`INGEST_HASH_MISMATCH {expected, actual}`) and whose kind and size pass `ingestFinish`'s check
 * (`ASSET_TYPE_UNSUPPORTED`, `ASSET_TOO_LARGE`), both refusals removing it; then placed as
 * `ingestFinish` places. No temporary: a content name already holding the declared bytes answers
 * (`created: false`), else `INGEST_NOT_FOUND`. Also rejects `INGEST_PLACE_REFUSED {reason:
 * rootMoved | symlink | notAFolder | name}`, `INVALID_REQUEST`, `IO_ERROR`. No staging session is
 * held or touched: the caller discards the staging folder after.
 */
export declare function ingestFinishFromTemp(request: IngestLeftRequest): Promise<IngestPlaced>;

/**
 * Removes `name` from `<projectRoot>/sources/` (the root still `rootIdentity`, `sources` reached
 * by handle, never through a link) only while it is the file `placed` (the identity
 * `ingestFinish` answered): a finish whose session ended meanwhile takes back what it created.
 * Resolves `false` when nothing of ours is there (gone, or another file now holds the name, which
 * stays). Rejects `INVALID_REQUEST` (not one plain name), `INGEST_PLACE_REFUSED {reason}`,
 * `IO_ERROR`.
 */
export declare function ingestRemovePlaced(projectRoot: string, rootIdentity: IngestRootIdentity, name: string, placed: IngestRootIdentity): Promise<boolean>;

/**
 * The name a file of `contentHash` sent as `name` places under first, `<stem>-<blake3:16>.<ext>`:
 * the name in NFC, each character outside `[A-Za-z0-9._-]` replaced by `_`, a leading dot by `_`,
 * trailing dots trimmed, the stem cut to 120 bytes, a Windows reserved name before the first dot
 * followed by `_`. Throws `INGEST_PLACE_REFUSED {reason: name}` for a name that is not one plain
 * path component, `INVALID_REQUEST` for a bad hash.
 */
export declare function ingestPlacedName(name: string, contentHash: string): string;

/**
 * Removes each `.~fin-<ulid>.tmp` in `<projectRoot>/sources/` not named in `keep` and unchanged
 * for 10 minutes, through the folder's handle (each checked again just before its removal, never
 * through a link); resolves to the names removed (none when there is no `sources`). Rejects
 * `INGEST_PLACE_REFUSED {reason: rootMoved | symlink | notAFolder}`, `INVALID_REQUEST`, `IO_ERROR`.
 */
export declare function ingestSweepTemps(
  projectRoot: string,
  rootIdentity: IngestRootIdentity,
  keep: string[],
): Promise<string[]>;

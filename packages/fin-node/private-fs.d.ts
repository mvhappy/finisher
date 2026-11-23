// Types of `private-fs.js`: the server lock and files and folders private to this user (5A Task 9).

/** A held exclusive file lock; the descriptor stays open until `release()` or process exit. */
export declare class ServerLock {
  private constructor();
  readonly path: string;
  /** Unlocks and closes the file (left in place). Idempotent. */
  release(): void;
}

/**
 * Opens or creates `path` (0600) and takes a non-blocking exclusive kernel lock
 * (`flock(LOCK_EX|LOCK_NB)` / `LockFileEx`). Throws a `FinNodeError` with code
 * `SERVER_RUNNING` if it is held (also by another descriptor in this process), or
 * `SERVER_START_FAILED` on I/O errors. The pid is written into the file for diagnostics only.
 */
export declare function lockExclusive(path: string): ServerLock;

/** What `checkPrivateDir` found. */
export interface PrivateDirReport {
  ok: boolean;
  /** The owner's SID (Windows only). */
  owner?: string | undefined;
  /** Why it is not private: `owner <sid>`, `allows <sid>`, `null dacl`, `unsupported ace <type>`. */
  problems: string[];
}

/**
 * Windows: the directory's owner is this user (or Administrators) and its DACL allows nobody
 * but this user, SYSTEM, Administrators and CREATOR OWNER. Elsewhere `{ ok: true }` (POSIX
 * modes are checked by the caller). Throws `SERVER_DATA_UNSAFE` when the path cannot be read.
 */
export declare function checkPrivateDir(path: string): PrivateDirReport;

/**
 * Creates `path` (and parents) private to this user: on Windows a protected DACL
 * `D:P(A;OICI;FA;;;<user>)(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)` owned by the user; elsewhere
 * mode 0700. Throws `SERVER_DATA_UNSAFE`.
 */
export declare function makePrivateDir(path: string): void;

/** A file made by `createPrivateFile`, open for its one write. */
export declare class PrivateFile {
  private constructor();
  readonly path: string;
  /** Writes all of `text`, fsyncs and closes; removes the file when a step fails (`IO_ERROR`). */
  commit(text: string): void;
  /** Closes and removes the file (nothing once it was committed). Idempotent. */
  discard(): void;
}

/**
 * Creates the new file `path` private to this user from creation (mode 0600 with `O_EXCL`; on
 * Windows `CREATE_NEW` with a protected owner-only DACL) and checks the open file before
 * anything is written: on Unix `fstat` (a regular file with one link, owned by the effective
 * user, no group or other bit), on Windows its owner and DACL. Throws `ALREADY_EXISTS`,
 * `IO_ERROR`, or `PRIVATE_FILE_UNSAFE` (the file is removed again) with `details.problems`.
 */
export declare function createPrivateFile(path: string): PrivateFile;

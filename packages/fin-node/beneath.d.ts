/**
 * The bytes of `path`, a regular file inside `root` (a canonical folder) joined with plain
 * components, none of them a symlink, decided on the open file (Linux `openat2`
 * `RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS`; elsewhere one no-follow open per component, or on
 * Windows no reparse point and a final path inside the root); never blocks on a FIFO. At most
 * `maxBytes`. Otherwise rejects with `PATH_NOT_ALLOWED` (`details.reason`: `outsideRoot` or
 * `symlink`), `ASSET_UNREADABLE` (`reason: NotAFile`, or a read error), `FILE_TOO_LARGE`, or
 * the open's error (`ASSET_NOT_FOUND` for a missing file).
 */
export declare function readBeneath(root: string, path: string, maxBytes: number): Promise<Buffer>;

/**
 * A folder's identity as `fs.stat(path, { bigint: true })` reports it (#620): its device (on
 * Windows the volume serial number; only its low 32 bits are compared there) and file id.
 */
export interface RootIdentity {
  readonly dev: bigint;
  readonly ino: bigint;
}

/**
 * The write twin of `readBeneath`: creates `path` (inside `root`, a canonical folder, joined with
 * plain components) holding `bytes` (owner-only on Unix; on Windows it inherits its folder's
 * access rules). Its folder must exist and is reached from the root's handle one folder handle at
 * a time, never by path (no symlink or reparse point at the root or on the way); the name is
 * created exclusively in that folder, so a file or link already there is never followed or
 * overwritten. With `expect`, the root's open handle must be that folder (#620): a root gone, or
 * a link, file or other folder in its place, is `PATH_NOT_ALLOWED {reason: projectReplaced}`.
 * Otherwise rejects with `ALREADY_EXISTS`, `PATH_NOT_ALLOWED` (`details.reason`: `outsideRoot`,
 * `symlink`, `notAFolder` or `projectReplaced`) or the I/O error (`ASSET_NOT_FOUND` for a missing
 * folder).
 */
export declare function createBeneath(root: string, path: string, bytes: Buffer, expect?: RootIdentity): Promise<void>;

/**
 * The folder twin of `createBeneath` (#396): makes the folder `path` (inside `root`, a canonical
 * folder, joined with plain components) and every folder on the way, each one made relative to
 * its parent's open handle from the root's and opened without following a link; a folder it
 * makes is owner-only on Unix (`0o700`) and inherits its parent's access rules on Windows, and an
 * existing folder is kept as it is. Nothing is made where a link leads, even one swapped in
 * meanwhile. `expect` as `createBeneath`'s. Otherwise rejects with `PATH_NOT_ALLOWED`
 * (`details.reason`: `outsideRoot`, `symlink`, `notAFolder` or `projectReplaced`) or the I/O
 * error.
 */
export declare function mkdirBeneath(root: string, path: string, expect?: RootIdentity): Promise<void>;

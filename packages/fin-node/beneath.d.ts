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

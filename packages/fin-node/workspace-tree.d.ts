import type { RootIdentity } from "./beneath.js";

/** A file's identity as listed: what must still hold for `workspaceRemove` to remove it. */
export interface TreeIdentity {
  /** Relative to the root, `/`-separated. */
  readonly path: string;
  /** Decimal: the device (on Windows the volume serial number) and the file id. */
  readonly dev: string;
  readonly ino: string;
  readonly size: number;
  /** Nanoseconds since the Unix epoch, decimal. */
  readonly mtimeNs: string;
  /** The inode's change time (Unix `st_ctime`, Windows `ChangeTime`), ns, decimal. */
  readonly ctimeNs: string;
}

export interface TreeFile extends TreeIdentity {
  /** 64 lower-case hex digits, for the sizes asked for. */
  readonly blake3?: string;
}

/**
 * The regular files under `dir` (relative to `root`, a canonical folder; `""` is the root), in
 * name order, depth first, at most 32 folders deep: no symlink, junction or other reparse point
 * is listed or entered. At most `max` files (`truncated` past it); a file whose size is in
 * `hashSizes` carries its BLAKE3 (read beneath the root without following a link). A `dir` that
 * is not there lists nothing; one reached through a link is `PATH_NOT_ALLOWED {reason: symlink}`.
 * With `expect` (#620), the root's open handle must be that folder (`PATH_NOT_ALLOWED {reason:
 * projectReplaced}`). The listing is advisory: `workspaceRemove` checks again.
 */
/** `workspaceScan`'s options: `depth` folder levels entered (1: `dir`'s own files; default 32), `hashPaths` the files hashed instead of by size. */
export interface ScanOptions {
  readonly depth?: number;
  readonly hashPaths?: readonly string[];
}

export declare function workspaceScan(root: string, dir: string, hashSizes: readonly number[], max: number, expect?: RootIdentity, options?: ScanOptions): Promise<{ files: TreeFile[]; truncated: boolean }>;

/**
 * Removes each of `files` relative to its parent folder's open handle, reached from `root`'s one
 * folder at a time without following a link, and only while the name is still a regular file
 * with the identity listed: `removed`, else `changed` (gone, replaced, changed, or a folder on
 * the way became a link: nothing is followed), `busy` (Windows: another process holds it open
 * without sharing deletion) or `failed` (an I/O error on that file: the others still go), in order. `expect` as `workspaceScan`'s (nothing is removed then).
 */
export declare function workspaceRemove(root: string, files: readonly TreeIdentity[], expect?: RootIdentity): Promise<Array<"removed" | "changed" | "busy" | "failed">>;

/**
 * Removes each of `folders` (relative to `root`, `/`-separated, deepest first) while it is empty,
 * relative to its parent folder's open handle reached from `root`'s without following a link
 * (#668): `removed`, else `changed` (not empty, gone, a link or a file, or a folder on the way
 * became a link; a folder above one not removed is not tried), `busy` (Windows) or `failed`, in
 * order. Which folders may go is the caller's to decide. `expect` as `workspaceScan`'s.
 */
export declare function workspaceRemoveFolders(root: string, folders: readonly string[], expect?: RootIdentity): Promise<Array<"removed" | "changed" | "busy" | "failed">>;

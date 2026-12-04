import type { FileInput, FileOutput, FileResult, FileRun } from "@finisher/core-types";
import type { CommitCancel } from "./probe.js";

/**
 * The run's input of the source `path` beneath the canonical `root` (8L Task 4, Decision 4):
 * its extension one of `accepts` (`FILE_TYPE_REFUSED {accepts}`), opened with no link at any
 * component below `root` and a regular file (`PATH_NOT_ALLOWED {reason}`, `ASSET_UNREADABLE`),
 * at most 2 GiB (`FILE_INPUT_TOO_LARGE {max}`), read whole and hashed: `{name, mediaType,
 * bytes, blake3}`, `name` the source's made plain.
 */
export declare function pluginFileMeasure(root: string, path: string, accepts: ReadonlyArray<string>): Promise<FileInput>;

/**
 * Copies the source `path` beneath the canonical `root` into the job's `inDir` as
 * `input.name`, exactly `input.bytes` through a hashing reader (made new, synced; an earlier
 * attempt's copy replaced). Rejects as `pluginFileMeasure` does, and `JOB_INPUT_INVALID {file,
 * reason: changed}` (no file left) when the source is no longer the run's bytes.
 */
export declare function pluginFileStage(root: string, path: string, inDir: string, input: FileInput, accepts: ReadonlyArray<string>): Promise<void>;

/**
 * An export's declared `files` held to the job's `outDir` after its process exited (8L Task 6,
 * Decision 6): each a plain name with an extension of its `mediaType`, one of `produces`;
 * opened by fin-shm's rule 1, the declared size, hashed; nothing else in `out/`. In order, each
 * with the BLAKE3 of what `out/` holds; a name in `placed` (an earlier run placed it) that is
 * gone from `out/` comes back without `blake3`. Rejects `FILE_OUTPUT_INVALID {file, reason:
 * name | extension | missing | link | notRegular | linked | size | undeclared}`.
 */
export declare function pluginFileOutputs(outDir: string, files: ReadonlyArray<FileOutput>, produces: ReadonlyArray<string>, placed?: ReadonlyArray<string>): Promise<Array<FileOutput & { readonly blake3?: string }>>;

/**
 * Whether `path` (absolute, canonical) is, by fin-shm's rule 1 (no link at any component, a
 * regular file with one link), a file of exactly `bytes` bytes with BLAKE3 `blake3`: an export's
 * staged copy held to the output that was checked (8L Task 6 review); with `held`, also of
 * identity `held.id` and, with `held.birth`, of that birth time, all read from the one handle
 * hashed (#942 review round 5). Missing or breaking the rule: `false`. Rejects `IO_ERROR`.
 */
export declare function pluginFileMatches(path: string, bytes: number, blake3: string, held?: { readonly id: string; readonly birth?: string }): Promise<boolean>;

/** What `pluginFileMove` placed: the identity (`"<dev>:<ino>"`) and birth time (nanoseconds since the epoch, decimal, where the file system keeps one) of the file now at its destination. */
export interface FileLanded {
  readonly id: string;
  readonly birth?: string;
}

/** How `pluginFileMove` moves: confined to `root` (identity `rootId`, `"<dev>:<ino>"`), never over a file. */
export interface PluginFileMoveOptions {
  /** Copy rather than rename. */
  copy: boolean;
  /** A copy leaves the source where it was. */
  keepSource: boolean;
  /** Land `0644 & !umask` (Windows: the folder's inherited ACL; a public move there always copies). */
  publicMode: boolean;
  root: string;
  rootId: string;
  /** The source must be the file of identity `expectId` and `expectSize` bytes (`SHM_REFUSED {reason: changed}`); both or neither. */
  expectId?: string | null;
  expectSize?: number | null;
  /** Test-hooks builds only: the no-replace rename takes the link fallback (a final move that copies). */
  linkFallback?: boolean | null;
  /**
   * A copy's temporary beside `to` is named with this nonce (decimal digits, a `u64`), made
   * exclusively: `.<name>.fin-shm-<pid>-<tempNonce>.tmp`.
   */
  tempNonce?: string | null;
  /**
   * With `tempNonce`: right after the temporary is made, before anything is written to it, its
   * identity is written to this file (synced): `<dev>:<ino>`, then `:<birth>` (nanoseconds since
   * the epoch) where the file system keeps one. A start-up sweep removes the temporary only while
   * it is that file (`pluginFileRemove`).
   */
  tempRecord?: string | null;
}

/**
 * Moves `from` (absolute; no link at any component) to `to` (absolute, below `options.root`) by
 * fin-shm's confined, no-replace commit (8L Task 6 review): `to`'s folder reached from the root's
 * handle one component at a time without following a link (missing folders made there), the
 * move relative to the folder walked. Resolves what landed (`FileLanded`): the identity of the
 * file now at `to` and its birth time, both from the handle moved or written, read after the move
 * (a rename can change a creation time: NTFS tunnelling, #942 review round 5), never from `to`'s
 * path. Rejects `SHM_REFUSED {reason}`:
 * `exists`, `escapes`, `changed`, `noSpace`, `cancelled`, …
 */
export declare function pluginFileMove(from: string, to: string, cap: number, options: PluginFileMoveOptions, cancel?: CommitCancel | null): Promise<FileLanded>;

/**
 * Removes `path` (absolute, below `root` of identity `rootId`) if it is still the file of
 * identity `id` and, with `evidence`, still exactly `evidence.bytes` long with BLAKE3
 * `evidence.blake3` (an identity can be reused once its file is gone): its folder reached from
 * the root's handle without following a link or making anything, the name opened and checked
 * there, then unlinked relative to it. Resolves `removed`, `gone` (nothing there) or `other`
 * (another file, left as it is); rejects on an I/O error, nothing removed.
 */
export declare function pluginFileRemove(root: string, rootId: string, path: string, id: string, evidence?: RemovalEvidence): Promise<"removed" | "gone" | "other">;

/** What `pluginFileRemove` holds a file to beyond its identity: its size and BLAKE3 (together), its birth time (nanoseconds since the epoch, decimal). */
export interface RemovalEvidence {
  readonly bytes?: number;
  readonly blake3?: string;
  readonly birth?: string;
}

/**
 * A `plugin.file` job's answer as fin-plugin-api's `FileResult::decode_checked` reads it against
 * its `run` and its command's `produces`: the `FileResult`, or throws `PLUGIN_OUTPUT_INVALID
 * {reason: schema, rule}` (`rule: decode` without the decoder's text) or `FILE_OUTPUT_INVALID
 * {file, reason}`.
 */
export declare function pluginFileResultCheck(result: unknown, run: FileRun, produces: ReadonlyArray<string>): FileResult;

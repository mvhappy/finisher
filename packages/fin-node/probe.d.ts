// Types of `probe.js`: probing media files and committing a job's output.

/** How `commitJobOutput` commits beside `copy` (6E Task 13). */
export interface CommitJobOptions {
  /** Refuse an existing destination atomically (`SHM_REFUSED {reason: exists}`) instead of replacing it. */
  noReplace?: boolean | null;
  /**
   * Confine the commit to this folder (absolute: the project's real root; an agent's export, 6E
   * Task 14 review): the destination's folder is walked from its handle without following a link
   * (missing folders made there) and the file moved relative to the folder walked;
   * `SHM_REFUSED {reason: escapes}` otherwise.
   */
  confineRoot?: string | null;
  /** With `confineRoot`: its identity when checked, `"<dev>:<ino>"` (`stat` with `bigint`); another folder there is `escapes`. */
  confineRootId?: string | null;
  /** The file lands `0644 & !umask` (Windows: the destination folder's ACL) instead of 0600. */
  publicMode?: boolean | null;
}

/**
 * A commit's cancel flag (6E Decision 16): passed to `commitJobOutput`, set by `cancel()` when the
 * hook that started the commit is interrupted. A copy stops at its next check (every 8 MiB),
 * removes its temporary and renames nothing; the commit rejects `SHM_REFUSED {reason: cancelled}`.
 */
export declare class CommitCancel {
  constructor();
  cancel(): void;
  readonly cancelled: boolean;
}

/**
 * Moves the finished file `from` (inside a job directory, absolute) to `to` (absolute; its
 * directory must exist), replacing it, with `maxBytes` as the cap. By default
 * `fin_shm::commit_output` (a rename: the destination is the writer's own inode, so call it
 * only once the worker has exited); with `copy`, `fin_shm::commit_output_copy`: the bytes of
 * the checked handle go into a temporary file the host creates beside `to` (`O_EXCL`, synced)
 * and that is renamed over it, so a worker that is still alive (warm) never holds the
 * destination. `options` (6E Task 13): `noReplace`, `publicMode`; `cancel` stops a copy. Rejects
 * with `SHM_REFUSED` (`details.file` is absolute, `details.reason`: `link`, `notRegular`,
 * `hardLinked`, `overCap`, `changed`, `busy`, `exists`, `noSpace`, `cancelled`, …) when `from` is
 * not a plain file of the job, the arrival is not the file that was checked, or the final step
 * cannot be made.
 */
export declare function commitJobOutput(from: string, to: string, maxBytes: number, copy?: boolean | undefined | null, options?: CommitJobOptions | null, cancel?: CommitCancel | null): Promise<void>;

/**
 * Probes a media file (MP4/MOV/M4A/WAV), image (PNG/JPEG/WebP), SVG, dotLottie, font
 * (TTF/OTF/TTC) or `.cube` LUT; resolves to `Probe` JSON (`{ kind, duration?, video?, audio?,
 * image?, lottie?, font?, lut?, fingerprint, size }`). Never blocks: anything but a regular file
 * (a folder, FIFO, socket or device) rejects with `ASSET_UNREADABLE`, `details.reason: "NotAFile"`.
 * An SVG is only sniffed (6D Decision 13: markup first, `<svg` in the first 64 KiB; fin-node
 * parses no SVG, so no size): with `stage`, its exact bytes are copied to that path from the
 * probe's own handle (`media.svgCheck`'s input); nothing is written for another kind.
 */
export declare function probe(path: string, stage?: string): Promise<string>;

/**
 * The BLAKE3 (64 hex digits) of the file at `stage` (a probe's copy under the server's data; looks
 * also hash an SVG's original, only to skip bytes with a kept refusal): the key of the
 * `media.svgCheck` and `media.templateCheck` verdicts (6D Decision 29, owner 2026-11-17: the whole
 * file's hash, not the sampled fingerprint). Streamed on the libuv pool; opened without following a link.
 */
export declare function stagedBlake3(stage: string): Promise<string>;

/**
 * `probe` of a file that must be inside `root` (a canonical folder): `path` is `root` joined
 * with plain components, none of them a symlink, decided on the open file (Linux `openat2`
 * `RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS`; elsewhere one no-follow open per component, or on
 * Windows no reparse point and a final path inside the root). Otherwise rejects with
 * `PATH_NOT_ALLOWED` (`details.reason`: `outsideRoot` or `symlink`). `stage` as `probe`'s.
 */
export declare function probeBeneath(root: string, path: string, stage?: string): Promise<string>;

/**
 * The local job-input materialiser (#327, arch D38): binds each input a media job's
 * `in/inputs.json` lists (with `request.inputs`, that list is written there first) where it is
 * on this server, and writes `in/inputs.local.json` (the one file of a job directory that may
 * hold a host path). `request` is JSON: `{inputs?, roots?, legacy?, fontCache?, cacheRoot?,
 * libraries?}` (`roots`: the `Roots` JSON value; `legacy`: a legacy asset's stored string by
 * asset id, from the prepare's answer; `cacheRoot`: `MediaCache.root`; `libraries`: `{id: {root,
 * expect, hydrate}}`). Resolves to `{reads, absent: [{input, reason}]}` JSON: the files and
 * folders to grant the worker, and the inputs bound absent (6A's refusals: `escapes`, `link`,
 * `changed`, `cloudOnly`, `unmapped`, `io`; `null`: not found).
 */
export declare function materialiseMediaInputs(inputDir: string, request: string): Promise<string>;

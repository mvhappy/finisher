// Types of `media-matte.js` (re-exported by `index.d.ts`): matte assets (6D Task 17, Decision 22).

/**
 * A `probe` answer (`Probe` JSON) of the file at `path` as a `matte` asset (6D Decision 22,
 * `asset.probe {as: "matte"}`): kind `matte` with the file's video stream and duration, its
 * audio ignored. A file with no video stream throws `UNSUPPORTED_CONTAINER` (`details.reason`
 * "a matte is a video file").
 */
export declare function probeAsMatte(probe: string, path: string): string;

/**
 * Moves the host's own finished, synced file `from` into `dir` (absolute, on one volume) as
 * `<prefix><BLAKE3 of its bytes><ext>`, never replacing a file (a matte into the project's
 * `assets/`): fin-store's write-once chain (a hard link, else the kernel's no-replace rename,
 * else check then rename, so SMB, exFAT and sync folders work; the last step is write-once
 * because the name is the content's), then `dir` is fsynced. `created` is false when the same
 * bytes were already there (`from` left in place). Rejects `CONFLICT {reason: contentMismatch}`
 * (a file under the name holds other bytes), `INVALID_REQUEST` (a prefix or extension that is
 * not `[A-Za-z0-9._-]`), `IO_ERROR {path}`.
 */
export declare function placeContentOnce(from: string, dir: string, prefix: string, ext: string): Promise<{ name: string; created: boolean }>;

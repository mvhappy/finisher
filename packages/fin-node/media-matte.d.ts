// Types of `media-matte.js` (re-exported by `index.d.ts`): matte assets (6D Task 17, Decision 22).

/**
 * A `probe` answer (`Probe` JSON) of the file at `path` as a `matte` asset (6D Decision 22,
 * `asset.probe {as: "matte"}`): kind `matte` with the file's video stream and duration, its
 * audio ignored. A file with no video stream throws `UNSUPPORTED_CONTAINER` (`details.reason`
 * "a matte is a video file").
 */
export declare function probeAsMatte(probe: string, path: string): string;

/**
 * Moves the host's own finished, synced file `from` to `to` (absolute, on one volume) without
 * ever replacing it (a matte into the project's `assets/`): fin-store's write-once chain (a hard
 * link, else the kernel's no-replace rename, else check then rename, so SMB, exFAT and sync
 * folders work), then `to`'s folder is fsynced. Resolves `true` once placed (`from` is gone),
 * `false` when `to` exists (both left as they were). Rejects `IO_ERROR {path}`.
 */
export declare function placeFileOnce(from: string, to: string): Promise<boolean>;

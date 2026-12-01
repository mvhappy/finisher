/** An asset kind the limits know (`packages/contracts/limits.json`); `font` and `lut` have none of their own. */
export type AssetLimitKind = "media" | "image" | "svg" | "lottieTemplate" | "font" | "lut";

/**
 * The linked-file limits of the file at `path` (#869), opened as the probe opens it (beneath the
 * canonical `root` when given, with no link on the way, never blocking on a FIFO), from its size
 * and first bytes only: none for a media file or image, 16 MiB an SVG or Lottie template. Rejects with
 * `ASSET_TOO_LARGE {path, size, max, kind}`, `ASSET_TYPE_UNSUPPORTED {path, detected?}` or the
 * open's error (`PATH_NOT_ALLOWED {reason}` beneath a root, `ASSET_NOT_FOUND`).
 */
export declare function assetCheck(root: string | undefined, path: string): Promise<{ kind: AssetLimitKind; size: number }>;

/**
 * Copies `path` (a regular file beneath the canonical `root`, each component opened without
 * following a link) into the new, owner-only file `dest` while hashing it, bounded by its kind's
 * placed limit (2 GiB a media file or image, 16 MiB an SVG or Lottie template; decided from the first bytes, before anything is written), then syncs it. Rejects as
 * `assetCheck` does, also `ASSET_TOO_LARGE` for a file that grows past its limit meanwhile, and
 * `IO_ERROR` for the staging file; a refusal leaves no `dest`.
 */
export declare function assetStage(root: string, path: string, dest: string): Promise<{ kind: AssetLimitKind; size: number; blake3: string }>;

/**
 * Makes the synced staging file `stage` read-only and places it into `dir` (on its volume) as
 * `<stem>-<first 16 hex digits of its BLAKE3>[.<ext>]`, write-once (fin-store's no-replace
 * chain): `created` false when the same bytes were already there. The staging file is gone
 * afterwards either way. `fingerprint` is the placed file's. Rejects `CONFLICT {reason:
 * contentMismatch}`, `INVALID_REQUEST` (a stem or extension that is not plain), `IO_ERROR`.
 */
export declare function assetPlace(stage: string, dir: string, stem: string, ext: string): Promise<{ name: string; created: boolean; fingerprint: string }>;

/** @internal `test-hooks` builds only. */
export declare const assetStageRewriteForTest: ((source: string, bytes: Buffer) => void) | undefined;

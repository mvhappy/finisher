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

/**
 * What `Engine.sweepMattes` resolves to, as JSON (#363 phase 1). `outcome`: `none` (no `assets/`
 * folder, or it is a link; no `matte-<blake3>.mp4` file; none old enough), `kept` (a doubt in
 * `doubts` kept every file: a fin-store sweep doubt code, or `unparsedRecord`; `storageNotLocal`
 * alone, on sync or network storage, when no old file there is one this server placed),
 * `swept` (the log was read; `removed` and `kept` say what happened to each unreferenced file).
 * On storage that is not local only the files this server placed (`Engine.placeMatte`) are
 * considered; the others are counted in `unrecorded`. A `kept` reason:
 * `linked` (more than one link), `changed` (not the file listed any more), `fence` (the lease
 * check failed; the sweep stopped there), `io` (the journal or the unlink failed). Each removal
 * is journaled first in `<server-data>/projects/<id>/matte-sweep.jsonl`.
 */
export interface MatteSweepReport {
  outcome: "none" | "kept" | "swept";
  doubts: string[];
  /** Matte-named regular files, linked ones included. */
  candidates: number;
  /** Candidates younger than the minimum age, or whose age is unknown. */
  young: number;
  /** Old candidates some record names. */
  referenced: number;
  /** Old candidates on storage that is not local that this server did not place: never considered there. */
  unrecorded: number;
  removed: { name: string; bytes: number; mtimeMs: number }[];
  kept: { name: string; reason: "linked" | "changed" | "fence" | "io" }[];
  /** Records (`txs` rows) read. */
  records: number;
  /** Quarantined records read. */
  quarantined: number;
}

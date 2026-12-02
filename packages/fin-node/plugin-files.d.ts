import type { FileInput, FileResult, FileRun } from "@finisher/core-types";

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
 * A `plugin.file` job's answer as fin-plugin-api's `FileResult::decode_checked` reads it against
 * its `run` and its command's `produces`: the `FileResult`, or throws `PLUGIN_OUTPUT_INVALID
 * {reason: schema, rule}` (`rule: decode` without the decoder's text) or `FILE_OUTPUT_INVALID
 * {file, reason}`.
 */
export declare function pluginFileResultCheck(result: unknown, run: FileRun, produces: ReadonlyArray<string>): FileResult;

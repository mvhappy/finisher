// 6B-2 Task 16 (Decision 17): the `media.frames` RPC's payload and answer, the RPC is `rpc/media.ts`'s.
import { Schema } from "effect";

/**
 * An analysis frame feed of a video asset's original (never a proxy; an offline original is
 * `ORIGINALS_MISSING`): `sample` is `{times: {times: [<rational s>…]}}` (at most 4,096),
 * `{stride: {everyFrames: n}}` or `{rate: {fps: <rational>}}` (at most 60, with an optional
 * `range: {start, end}`, ended at the video's end); `rgb8` (default) or `gray8` frames whose
 * longest side is `maxSide` px (16–1024, 256 by default, never upscaled), computed on this
 * machine's GPU and keyed by its identity (Decision 14). A cache hit answers at once; otherwise a
 * `media.frames` job is submitted and, unless `wait: false`, waited for (up to 10 minutes).
 * `branch` defaults to `main`.
 * Rationals are canonical (`1/2`, `3`: not `2/4`, `+1` or `3/1`); another spelling is
 * `INVALID_REQUEST {field}`.
 */
export const MediaFramesPayload = Schema.Struct({
  projectId: Schema.String,
  asset: Schema.String,
  branch: Schema.optional(Schema.String),
  sample: Schema.Unknown,
  maxSide: Schema.optional(Schema.Number),
  format: Schema.optional(Schema.Literals(["rgb8", "gray8"])),
  range: Schema.optional(Schema.Struct({ start: Schema.String, end: Schema.String })),
  wait: Schema.optional(Schema.Boolean),
});
/** `{key, state: ready | making, cached?, job?, result?}`: `result` is the generated `FramesResult`; the entry's files (`frames-<k>.bin`, `index.bin`, `feed.json`) are fetched with `media.url`. */
export { MediaFramesSuccess } from "./media-results.ts";

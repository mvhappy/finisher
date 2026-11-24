// Types of `media-frames.js` (re-exported by `index.d.ts`): the plan of `media.frames` (6B-2 plan
// Task 16, Decisions 14 and 17). The request, the answer and the identity are fin-media's
// `FramesPlanRequest`, `FramesPlan` and `FeedGpu`, generated into `@finisher/core-types`.
import type { FeedGpu, FramesPlan, FramesPlanRequest, GpuAdapter, Size } from "@finisher/core-types";

/**
 * #254: checks a `media.frames` request's own fields (`sample`, `maxSide`, `format`, `range`)
 * before anything is read. Throws `INVALID_REQUEST {field}` (the field's path in the request,
 * such as `sample.rate.fps`, with a fix) for the first of a bad shape or out of range; times and
 * rates must be canonical rationals.
 */
export declare function mediaFramesCheck(request: Pick<FramesPlanRequest, "sample" | "maxSide" | "format" | "range">): void;

/**
 * 6B-2 Task 16: the cache key a `media.frames` job of the source will commit under (with the
 * GPU identity `gpu` and the decoder the report names first for the codec), its frame count (an
 * upper bound for a rate: the worker ends it at the video's end), size and chunk items. Throws
 * `CODEC_UNAVAILABLE` when no listed backend decodes the codec, `MEDIA_LIMIT` past the entry's
 * limits, `INVALID_REQUEST {field}` for a request field as `mediaFramesCheck` refuses it,
 * `INVALID_REQUEST` for a host-filled field that does not parse, and `JOB_PARAMS_INVALID {field}`
 * for one the params refuse (`gpu.*`).
 */
export declare function mediaFramesPlan(request: FramesPlanRequest): FramesPlan;

/** The size of a feed of a source shown at `display` with longest side `maxSide` (fin-media's `feed_size`). */
export declare function mediaFeedSize(display: Size, maxSide: number): Size;

/**
 * The feed identity of the capability report's `gpu` (fin-media's `FeedGpu::of`: an adapter
 * without driver strings is identified by its backend, name and this machine's OS build), or
 * `null` when the answer has no driver identity (re-probe first).
 */
export declare function mediaFeedGpu(adapter: GpuAdapter): FeedGpu | null;

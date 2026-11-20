// Types of `media-frames.js` (re-exported by `index.d.ts`): the plan of `media.frames` (6B-2 plan
// Task 16, Decisions 14 and 17). The request, the answer and the identity are fin-media's
// `FramesPlanRequest`, `FramesPlan` and `FeedGpu`, generated into `@finisher/core-types`.
import type { FeedGpu, FramesPlan, FramesPlanRequest, GpuAdapter, Size } from "@finisher/core-types";

/**
 * 6B-2 Task 16: the cache key a `media.frames` job of the source will commit under (with the
 * GPU identity `gpu` and the decoder the report names first for the codec), its frame count (an
 * upper bound for a rate: the worker ends it at the video's end), size and chunk items. Throws
 * `CODEC_UNAVAILABLE` when no listed backend decodes the codec, `JOB_PARAMS_INVALID` or
 * `MEDIA_LIMIT` for a request the params would refuse, `INVALID_REQUEST` when it does not parse.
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

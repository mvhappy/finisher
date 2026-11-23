// `media.frames`' plan and feed identity (6B-2 Task 16) over crates/fin-node/src/media/frames.rs.
import { native, sync } from "./native.js";

/** A `media.frames` request's own fields, checked before anything is read; see `media-frames.d.ts`. */
export function mediaFramesCheck(request) {
  sync(() => native.mediaFramesCheck(JSON.stringify(request)));
}

/** An analysis frame feed's cache key, count and chunks before its job is submitted; see `media-frames.d.ts`. */
export function mediaFramesPlan(request) {
  return JSON.parse(sync(() => native.mediaFramesPlan(JSON.stringify(request))));
}

/** The size of a feed's frames; see `media-frames.d.ts`. */
export function mediaFeedSize(display, maxSide) {
  return JSON.parse(sync(() => native.mediaFeedSize(JSON.stringify(display), maxSide)));
}

/** The feed identity of the capability report's GPU, or `null`; see `media-frames.d.ts`. */
export function mediaFeedGpu(adapter) {
  return JSON.parse(sync(() => native.mediaFeedGpu(JSON.stringify(adapter))));
}

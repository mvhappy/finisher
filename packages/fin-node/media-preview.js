// `media.previewFrames`' plan (6F Task 19) over crates/fin-node/src/media/preview.rs.
import { native, sync } from "./native.js";

/** One preview frame's cache key, size and file before its job is submitted; see `media-preview.d.ts`. */
export function mediaPreviewFramesPlan(request) {
  return JSON.parse(sync(() => native.mediaPreviewFramesPlan(JSON.stringify(request))));
}

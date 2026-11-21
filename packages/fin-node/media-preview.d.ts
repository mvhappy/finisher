// Types of `media-preview.js` (re-exported by `index.d.ts`): the plan of one `media.previewFrames`
// frame (6F plan Task 19, Decision 22). The request and the answer are fin-media's
// `PreviewFramePlanRequest` and `PreviewFramePlan`, generated into `@finisher/core-types`.
import type { PreviewFramePlan, PreviewFramePlanRequest } from "@finisher/core-types";

/**
 * 6F Task 19 (Decision 22): the `preview` cache key a frame will be committed under (the plan's
 * BLAKE3, the render selection, the size drawn and the fingerprints of the assets the plan names),
 * the size (the plan's resolution fitted inside `maxSide`, never enlarged) and the entry's file
 * name, from the plan JSON exactly as `eval.frame` answers it. Throws `INVALID_REQUEST` for a
 * request or plan that does not parse, `JOB_PARAMS_INVALID` for a side, time or selection out of range.
 */
export declare function mediaPreviewFramesPlan(request: PreviewFramePlanRequest): PreviewFramePlan;

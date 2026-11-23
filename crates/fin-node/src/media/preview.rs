//! `mediaPreviewFramesPlan` (6F plan Task 19, Decision 22): the cache key, size and file name of
//! one `media.previewFrames` frame, computed by the host from the plan `eval.frame` answers before
//! it submits (the worker computes the key again from the snapshot it reads, `PLAN_MISMATCH
//! {reason: cacheKey}` when they differ). fin-media's `plan_preview_frame` over the generated
//! `PreviewFramePlanRequest` and `PreviewFramePlan`.

use fin_core::CoreError;
use fin_media::jobs::{PreviewFramePlanRequest, plan_preview_frame};
use napi::bindgen_prelude::*;
use napi_derive::napi;

use super::request_fields::request_refusal;
use crate::{encode, reject};

/// The request fields `media.previewFrames` takes that its plan checks.
const PREVIEW_FIELDS: &[&str] = &["maxSide", "at", "layers"];

/// `PreviewFramePlanRequest` JSON → `PreviewFramePlan` JSON; rejects `INVALID_REQUEST` for a
/// request or plan that does not parse and for a side, time or selection out of range
/// (`{field}` as `media.previewFrames` takes it: every refusal of an RPC's request fields is
/// `INVALID_REQUEST`, control-plane spec §4.3).
#[napi(catch_unwind)]
pub fn media_preview_frames_plan(request_json: String) -> Result<String> {
    let req: PreviewFramePlanRequest = serde_json::from_str(&request_json).map_err(|e| {
        reject(CoreError::new(
            "INVALID_REQUEST",
            format!("mediaPreviewFramesPlan: {e}"),
        ))
    })?;
    encode(
        &plan_preview_frame(req)
            .map_err(|e| reject(request_refusal("media.previewFrames", PREVIEW_FIELDS, e)))?,
    )
}

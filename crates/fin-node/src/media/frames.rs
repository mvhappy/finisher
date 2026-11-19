//! `mediaFramesPlan` and `mediaFeedGpu` (plan 6B-2 Task 16, Decisions 14 and 17): the cache key
//! a `media.frames` job of a source will commit under, its frame count and chunk items, computed
//! by the host before it submits (the worker recomputes the key from its own GPU's identity and
//! the decoder class it opened, `GPU_UNAVAILABLE {reason: adapterChanged, actual}` or
//! `PLAN_MISMATCH {reason: cacheKey}` when they differ); and the feed identity of the capability
//! report's GPU (`FeedGpu::of`, this machine's OS build included). fin-media's `plan_frames` over
//! the generated `FramesPlanRequest` and `FramesPlan`.

use fin_core::CoreError;
use fin_media::jobs::{FeedGpu, FramesPlanRequest, GpuAdapter, plan_frames};
use napi::bindgen_prelude::*;
use napi_derive::napi;

use crate::{encode, reject};

fn bad(what: &str, e: serde_json::Error) -> Error {
    reject(CoreError::new("INVALID_REQUEST", format!("{what}: {e}")))
}

/// `FramesPlanRequest` JSON → `FramesPlan` JSON; rejects `CODEC_UNAVAILABLE` when no listed
/// backend decodes the source's codec, `JOB_PARAMS_INVALID` or `MEDIA_LIMIT` for a request the
/// params would refuse, and `INVALID_REQUEST` for one that does not parse.
#[napi(catch_unwind)]
pub fn media_frames_plan(request_json: String) -> Result<String> {
    let req: FramesPlanRequest =
        serde_json::from_str(&request_json).map_err(|e| bad("mediaFramesPlan", e))?;
    encode(&plan_frames(req).map_err(reject)?)
}

/// The capability report's `GpuAdapter` JSON → its `FeedGpu` JSON, or `null` for an answer
/// without a driver identity (the host re-probes first).
#[napi(catch_unwind)]
pub fn media_feed_gpu(adapter_json: String) -> Result<String> {
    let a: GpuAdapter = serde_json::from_str(&adapter_json).map_err(|e| bad("mediaFeedGpu", e))?;
    encode(&FeedGpu::of(&a))
}

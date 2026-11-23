//! `mediaFramesPlan` and `mediaFeedGpu` (plan 6B-2 Task 16, Decisions 14 and 17): the cache key
//! a `media.frames` job of a source will commit under, its frame count and chunk items, computed
//! by the host before it submits (the worker recomputes the key from its own GPU's identity and
//! the decoder class it opened, `GPU_UNAVAILABLE {reason: adapterChanged, actual}` or
//! `PLAN_MISMATCH {reason: cacheKey}` when they differ); and the feed identity of the capability
//! report's GPU (`FeedGpu::of`, this machine's OS build included); and `mediaFeedSize`, the size a
//! feed's frames have (`feed_size`), which the host checks a made entry against. fin-media's
//! `plan_frames` over the generated `FramesPlanRequest` and `FramesPlan`.

use fin_core::CoreError;
use fin_media::Size;
use fin_media::frames::feed_size;
use fin_media::jobs::{FeedGpu, FramesPlanRequest, GpuAdapter, plan_frames};
use napi::bindgen_prelude::*;
use napi_derive::napi;

use super::request_fields::{FRAMES_FIELDS, frames_fields, request_refusal};
use crate::{encode, reject};

fn bad(what: &str, e: serde_json::Error) -> Error {
    reject(CoreError::new("INVALID_REQUEST", format!("{what}: {e}")))
}

/// A `media.frames` request's own fields (`{sample, maxSide?, format?, range?}` JSON), checked
/// before anything is read: `INVALID_REQUEST {field}` (the RPC's path, a fix) for the first of a
/// bad shape or out of range (#254).
#[napi(catch_unwind)]
pub fn media_frames_check(request_json: String) -> Result<()> {
    let v: serde_json::Value =
        serde_json::from_str(&request_json).map_err(|e| bad("mediaFramesCheck", e))?;
    frames_fields("media.frames", &v).map_err(reject)
}

/// `FramesPlanRequest` JSON → `FramesPlan` JSON; rejects `CODEC_UNAVAILABLE` when no listed
/// backend decodes the source's codec, `MEDIA_LIMIT` past the entry's limits, `INVALID_REQUEST
/// {field}` for a request field (`sample`, `maxSide`, `format`, `range`) of a bad shape or out of
/// range (`{field}` as `media.frames` takes it: every refusal of an RPC's request fields is
/// `INVALID_REQUEST`, control-plane spec §4.3), `INVALID_REQUEST` for a host-filled field that
/// does not parse, and the params' `JOB_PARAMS_INVALID {field}` for one they refuse (`gpu.*`).
#[napi(catch_unwind)]
pub fn media_frames_plan(request_json: String) -> Result<String> {
    let v: serde_json::Value =
        serde_json::from_str(&request_json).map_err(|e| bad("mediaFramesPlan", e))?;
    frames_fields("media.frames", &v).map_err(reject)?;
    let req: FramesPlanRequest =
        serde_json::from_value(v).map_err(|e| bad("mediaFramesPlan", e))?;
    encode(
        &plan_frames(req).map_err(|e| reject(request_refusal("media.frames", FRAMES_FIELDS, e)))?,
    )
}

/// The capability report's `GpuAdapter` JSON → its `FeedGpu` JSON, or `null` for an answer
/// without a driver identity (the host re-probes first).
#[napi(catch_unwind)]
pub fn media_feed_gpu(adapter_json: String) -> Result<String> {
    let a: GpuAdapter = serde_json::from_str(&adapter_json).map_err(|e| bad("mediaFeedGpu", e))?;
    encode(&FeedGpu::of(&a))
}

/// The size of a feed of a source shown at `display` (`Size` JSON) with longest side
/// `max_side`: fin-media's `feed_size` (`MEDIA_LIMIT {limit: frameFeedSize}` under 16 px).
#[napi(catch_unwind)]
pub fn media_feed_size(display_json: String, max_side: u32) -> Result<String> {
    let display: Size = serde_json::from_str(&display_json).map_err(|e| bad("mediaFeedSize", e))?;
    let side = u16::try_from(max_side)
        .map_err(|_| reject(CoreError::new("INVALID_REQUEST", "mediaFeedSize: maxSide")))?;
    encode(&feed_size(display, side).map_err(reject)?)
}

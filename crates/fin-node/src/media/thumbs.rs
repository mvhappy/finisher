//! `mediaThumbsPlan` (plan 6B-1 Task 15, Decision 11): the cache key a `media.thumbs` job of a
//! source will commit under, and its items, computed by the host before it submits (the worker
//! computes the key again from the original's decoder class, `PLAN_MISMATCH {reason: cacheKey}`
//! when they differ). fin-media's `plan_thumbs` over the generated `ThumbsPlanRequest` and
//! `ThumbsPlan`.

use fin_core::CoreError;
use fin_media::jobs::{ThumbsPlanRequest, plan_thumbs};
use napi::bindgen_prelude::*;
use napi_derive::napi;
use serde_json::Value;

use super::request_fields::thumbs_times;
use crate::{encode, reject};

fn bad(what: &str, e: serde_json::Error) -> Error {
    reject(CoreError::new("INVALID_REQUEST", format!("{what}: {e}")))
}

/// A `media.thumbs` request's `at` (`{at}` JSON), checked before anything is read: `INVALID_REQUEST
/// {field: at}` with a fix for a list that is not one of canonical rational times (#254).
#[napi(catch_unwind)]
pub fn media_thumbs_check(request_json: String) -> Result<()> {
    let v: Value = serde_json::from_str(&request_json).map_err(|e| bad("mediaThumbsCheck", e))?;
    match v.get("at").filter(|at| !at.is_null()) {
        Some(at) => thumbs_times("media.thumbs", at).map_err(reject),
        None => Ok(()),
    }
}

/// `ThumbsPlanRequest` JSON → `ThumbsPlan` JSON; rejects `CODEC_UNAVAILABLE` when no listed
/// backend decodes the source's codec, `INVALID_REQUEST {field: at}` for a time spelled
/// otherwise than a canonical rational (the request's `at`), and `INVALID_REQUEST` for a request
/// that does not parse.
#[napi(catch_unwind)]
pub fn media_thumbs_plan(request_json: String) -> Result<String> {
    let v: Value = serde_json::from_str(&request_json).map_err(|e| bad("mediaThumbsPlan", e))?;
    if let Some(at) = v.pointer("/mode/thumbs/times") {
        thumbs_times("media.thumbs", at).map_err(reject)?;
    }
    let req: ThumbsPlanRequest =
        serde_json::from_value(v).map_err(|e| bad("mediaThumbsPlan", e))?;
    encode(&plan_thumbs(req).map_err(reject)?)
}

//! `media.previewFrames` v1 (6F plan Task 19, Decision 22; spec §12): server-rendered scrub
//! frames for a client without WebGPU, and the Lottie rasters of the preview while T2 is
//! unmeasured (layer-only renders). The look pipeline (proxies first) at a display size of at most
//! [`PREVIEW_MAX_SIDE`], each frame a lossless WebP in its own `preview` cache entry
//! ([`PREVIEW`], v1), which the client fetches with `media.url`.
//!
//! - **The key** of a frame's entry ([`preview_key_input`]): the plan's BLAKE3 as the entry's
//!   `fingerprint`, and as params the render selection (`"all"`, or the sorted, de-duplicated
//!   `layers` item ids: a full frame and a layer-only render of one time never share an entry),
//!   the size drawn and the content fingerprint of every asset the plan names (a plan names
//!   assets by id only, so an asset whose content changed under the same id is another key);
//!   `RENDER_VERSION` through [`KeyInput::new`]. Its decoder class is `software`: a frame mixes
//!   sources, and the look's T1 rule, not the decoder, bounds its pixels.
//! - **The host plans** each frame before it submits ([`plan_preview_frame`], fin-node's
//!   `mediaPreviewFramesPlan`) from the plan JSON `eval.frame` answers; the worker evaluates the
//!   plan again, checks it against the host's sample (`PLAN_MISMATCH`), and computes the key
//!   again from the snapshot it reads (`PLAN_MISMATCH {reason: cacheKey}` when they differ).
//! - **The file** of a frame is named from host values only:
//!   `<n>_<d>-<w>x<h>-<plan hash, 8 hex>.webp` (spec decision 19's form, [`preview_file_name`]).
//! - **Pixels:** a full frame is the look's RGBA on opaque black, losslessly; a layer-only frame
//!   draws those items alone on transparent black and is written with straight (not
//!   premultiplied) alpha, as WebP holds it.

use std::collections::BTreeMap;

use fin_core::eval::FramePlan;
use fin_core::{CoreError, Rational};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::invalid;
use super::look::PlanSample;
use super::look::{GpuAdapter, LookNotice, LookProxyFallback, LookSkipped, LookSource, LookStats};
use crate::backend::VendorClass;
use crate::cache::{CacheKey, KeyInput, Recipe};
use crate::info::Size;

/// The most times one `media.previewFrames` renders.
pub const PREVIEW_MAX_TIMES: usize = 8;

/// The longest side of a preview frame.
pub const PREVIEW_MAX_SIDE: u32 = 960;

/// The longest side when the request names none.
pub const PREVIEW_DEFAULT_SIDE: u32 = 640;

/// The most items one layer-only render selects.
pub const PREVIEW_MAX_LAYERS: usize = 64;

/// The longest item id a selection may name.
const ITEM_ID_MAX: usize = 128;

/// The `preview` recipe: one server-rendered preview frame (6F Decision 22).
pub const PREVIEW: Recipe = Recipe {
    name: "preview",
    version: 1,
};

/// `media.previewFrames` v1: frames of `timeline` at each time of `at`, each into the cache
/// entry `out/<keys[i]>/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreviewFramesParams {
    pub timeline: String,
    /// Distinct timeline times in seconds (not negative), 1 to [`PREVIEW_MAX_TIMES`] of them.
    pub at: Vec<Rational>,
    /// The longest side drawn, 1 to [`PREVIEW_MAX_SIDE`]: the timeline's resolution fitted
    /// inside, never enlarged ([`preview_size`]).
    pub max_side: u32,
    /// Draw these items alone on transparent black (sorted, distinct, 1 to
    /// [`PREVIEW_MAX_LAYERS`]); every layer when absent. Top-level layers only: an item inside a
    /// nested timeline is not selectable (select its group item instead). A video layer's
    /// straight-alpha raster clips where its source is out of gamut (RGB above 1.0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layers: Option<Vec<String>>,
    /// The cache key of each frame, in `at` order, as the host planned it.
    pub keys: Vec<String>,
    /// One sample per time, as `media.look`'s: `prepare` hands them to the worker as
    /// `extra.planSamples`; a submitter leaves them out.
    #[serde(default)]
    pub plan_samples: Vec<PlanSample>,
    /// The project, branch and rev the host planned from (the kind's `dedupe` and `prepare`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rev: Option<u64>,
}

/// `layers` as a selection: sorted and de-duplicated.
pub fn normalise_layers(layers: &[String]) -> Vec<String> {
    let mut out = layers.to_vec();
    out.sort();
    out.dedup();
    out
}

fn check_max_side(max_side: u32) -> Result<(), CoreError> {
    if (1..=PREVIEW_MAX_SIDE).contains(&max_side) {
        return Ok(());
    }
    Err(invalid(
        "maxSide",
        format!("1 to {PREVIEW_MAX_SIDE}, not {max_side}"),
    ))
}

fn check_layers(layers: &[String]) -> Result<(), CoreError> {
    if layers.is_empty() || layers.len() > PREVIEW_MAX_LAYERS {
        return Err(invalid(
            "layers",
            format!("1 to {PREVIEW_MAX_LAYERS} items, not {}", layers.len()),
        ));
    }
    if layers.iter().any(|l| l.is_empty() || l.len() > ITEM_ID_MAX) {
        return Err(invalid(
            "layers",
            format!("item ids of 1 to {ITEM_ID_MAX} bytes"),
        ));
    }
    if normalise_layers(layers) != layers {
        return Err(invalid("layers", "sorted and distinct".into()));
    }
    Ok(())
}

impl PreviewFramesParams {
    /// The checks serde cannot make: counts, sides, the selection and one key per time.
    pub fn check(&self) -> Result<(), CoreError> {
        if self.at.is_empty() || self.at.len() > PREVIEW_MAX_TIMES {
            return Err(invalid(
                "at",
                format!("1 to {PREVIEW_MAX_TIMES} times, not {}", self.at.len()),
            ));
        }
        if self.at.iter().any(|t| *t < Rational::zero()) {
            return Err(invalid("at", "times are 0 or more".into()));
        }
        let mut seen = self.at.clone();
        seen.sort();
        seen.dedup();
        if seen.len() != self.at.len() {
            return Err(invalid("at", "distinct times".into()));
        }
        check_max_side(self.max_side)?;
        if let Some(l) = &self.layers {
            check_layers(l)?;
        }
        if self.keys.len() != self.at.len() {
            return Err(invalid(
                "keys",
                format!("one per time ({}), not {}", self.at.len(), self.keys.len()),
            ));
        }
        for k in &self.keys {
            CacheKey::parse(k).map_err(|_| invalid("keys", format!("not a cache key: {k:?}")))?;
        }
        Ok(())
    }

    /// The sample for time `t` (the first, should several be given).
    pub fn sample(&self, t: Rational) -> Option<&PlanSample> {
        self.plan_samples.iter().find(|s| s.at == t)
    }
}

/// The size a frame of a `res` timeline is drawn at: fitted inside `max_side` × `max_side`, the
/// aspect kept (each side rounded to the nearest pixel, at least 1), never enlarged.
pub fn preview_size(res: Size, max_side: u32) -> Size {
    let long = res.width.max(res.height);
    if long <= max_side || long == 0 {
        return res;
    }
    let fit = |side: u32| {
        let scaled =
            (u64::from(side) * u64::from(max_side) * 2 + u64::from(long)) / (2 * u64::from(long));
        u32::try_from(scaled).unwrap_or(max_side).max(1)
    };
    Size::new(fit(res.width), fit(res.height))
}

/// The ids among `known`'s (the snapshot's assets, id → content fingerprint) that `plan`
/// names, with their fingerprints: every string of the plan that is an asset id (a clip's
/// source, a graphic's template, a mask's matte, a LUT or image slot, a nested timeline's
/// layers), so no field is missed; a caption's text equal to an id only adds a fingerprint.
pub fn plan_assets(plan: &Value, known: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut stack = vec![plan];
    while let Some(v) = stack.pop() {
        match v {
            Value::String(s) => {
                if let Some(fp) = known.get(s) {
                    out.insert(s.clone(), fp.clone());
                }
            }
            Value::Array(a) => stack.extend(a.iter()),
            Value::Object(m) => stack.extend(m.values()),
            _ => {}
        }
    }
    out
}

/// The key input of a frame's entry (module docs).
pub fn preview_key_input(
    plan_hash: &str,
    assets: &BTreeMap<String, String>,
    layers: Option<&[String]>,
    size: Size,
) -> KeyInput {
    let selection = layers.map_or_else(|| json!("all"), |l| json!(l));
    KeyInput::new(
        plan_hash,
        PREVIEW,
        json!({
            "selection": selection,
            "width": size.width,
            "height": size.height,
            "assets": assets,
        }),
        VendorClass::Software,
    )
}

/// `<n>_<d>-<w>x<h>-<plan hash, 8 hex>.webp` (module docs).
pub fn preview_file_name(at: Rational, size: Size, plan_hash: &str) -> String {
    let short = plan_hash.get(..8).unwrap_or(plan_hash);
    format!(
        "{}_{}-{}x{}-{short}.webp",
        at.num(),
        at.den(),
        size.width,
        size.height
    )
}

/// The BLAKE3 of a plan's compact JSON (plan 6A Decision 4), lowercase hex.
pub fn plan_json_hash(plan_json: &str) -> String {
    blake3::hash(plan_json.as_bytes()).to_hex().to_string()
}

/// `plan` with only the selected top-level layers, bottom first as they were.
pub fn select_layers(plan: &FramePlan, layers: &[String]) -> FramePlan {
    let mut out = plan.clone();
    out.layers.retain(|l| layers.binary_search(&l.item).is_ok());
    out
}

/// What `mediaPreviewFramesPlan` (fin-node) is asked: one frame before its job is submitted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreviewFramePlanRequest {
    pub at: Rational,
    /// The plan at `at` exactly as `eval.frame` answers it (its compact JSON).
    pub plan_json: String,
    /// The snapshot's assets: id → content fingerprint.
    pub assets: BTreeMap<String, String>,
    pub max_side: u32,
    /// The selection, as the request gave it (normalised here).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layers: Option<Vec<String>>,
}

/// One planned frame: its plan hash, cache key, size and file name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PreviewFramePlan {
    pub at: Rational,
    /// The plan's BLAKE3 (lowercase hex).
    pub plan: String,
    pub key: String,
    pub width: u32,
    pub height: u32,
    /// The entry's one file.
    pub file: String,
    /// The selection, normalised; absent for a full frame.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layers: Option<Vec<String>>,
}

/// Plans one frame ([`PreviewFramePlanRequest`]): `INVALID_REQUEST` for a plan that does not
/// parse, `JOB_PARAMS_INVALID` for a side, time or selection out of range.
pub fn plan_preview_frame(req: PreviewFramePlanRequest) -> Result<PreviewFramePlan, CoreError> {
    check_max_side(req.max_side)?;
    if req.at < Rational::zero() {
        return Err(invalid("at", "times are 0 or more".into()));
    }
    let layers = req.layers.as_deref().map(normalise_layers);
    if let Some(l) = &layers {
        check_layers(l)?;
    }
    let value: Value = serde_json::from_str(&req.plan_json).map_err(|e| {
        CoreError::new(
            "INVALID_REQUEST",
            format!("mediaPreviewFramesPlan: planJson: {e}"),
        )
    })?;
    let plan: FramePlan = serde_json::from_value(value.clone()).map_err(|e| {
        CoreError::new(
            "INVALID_REQUEST",
            format!("mediaPreviewFramesPlan: planJson: {e}"),
        )
    })?;
    let hash = plan_json_hash(&req.plan_json);
    let res = Size::new(plan.resolution.width, plan.resolution.height);
    let size = preview_size(res, req.max_side);
    let assets = plan_assets(&value, &req.assets);
    let key = CacheKey::compute(&preview_key_input(&hash, &assets, layers.as_deref(), size));
    Ok(PreviewFramePlan {
        at: req.at,
        file: preview_file_name(req.at, size, &hash),
        plan: hash,
        key: key.as_str().to_string(),
        width: size.width,
        height: size.height,
        layers,
    })
}

/// One rendered frame of a `media.previewFrames`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PreviewFrame {
    pub at: Rational,
    /// The cache entry the frame is in.
    pub key: String,
    /// The entry's file (lossless WebP).
    pub file: String,
    pub width: u32,
    pub height: u32,
    /// The plan's BLAKE3 (lowercase hex).
    pub plan: String,
    pub source: LookSource,
    /// The WebP's size in bytes (6F Owner question 6 (a): bytes and time per frame).
    pub bytes: u64,
    /// Decode, composite and readback of this frame, in microseconds (the WebP encode excluded).
    pub render_micros: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub proxy_fallbacks: Vec<LookProxyFallback>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notices: Vec<LookNotice>,
}

/// What `media.previewFrames` v1 answers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PreviewFramesResult {
    /// In `at` order.
    pub frames: Vec<PreviewFrame>,
    /// Every frame's, in `at` order (the selected layers' only, for a layer-only render).
    pub skipped: Vec<LookSkipped>,
    pub adapter: GpuAdapter,
    pub stats: LookStats,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(n: i64, d: i64) -> Rational {
        Rational::new(n, d).unwrap()
    }

    fn params() -> PreviewFramesParams {
        PreviewFramesParams {
            timeline: "tl1".into(),
            at: vec![r(1, 2)],
            max_side: 640,
            layers: None,
            keys: vec!["a".repeat(64)],
            plan_samples: vec![],
            project_id: None,
            branch: None,
            rev: None,
        }
    }

    #[test]
    fn checks_counts_sides_selections_and_keys() {
        assert!(params().check().is_ok());
        let mut p = params();
        p.at = vec![Rational::zero(); PREVIEW_MAX_TIMES + 1];
        p.keys = vec!["a".repeat(64); PREVIEW_MAX_TIMES + 1];
        assert_eq!(p.check().unwrap_err().details["field"], "at");
        let mut p = params();
        p.at = vec![r(1, 2), r(2, 4)];
        p.keys = vec!["a".repeat(64); 2];
        assert_eq!(p.check().unwrap_err().details["field"], "at");
        for side in [0, PREVIEW_MAX_SIDE + 1] {
            let mut p = params();
            p.max_side = side;
            assert_eq!(p.check().unwrap_err().details["field"], "maxSide");
        }
        for bad in [
            vec![],
            vec!["b".into(), "a".into()],
            vec!["a".into(), "a".into()],
        ] {
            let mut p = params();
            p.layers = Some(bad);
            assert_eq!(p.check().unwrap_err().details["field"], "layers");
        }
        let mut p = params();
        p.keys = vec!["x".into()];
        assert_eq!(p.check().unwrap_err().details["field"], "keys");
    }

    #[test]
    fn sizes_fit_and_never_grow() {
        assert_eq!(
            preview_size(Size::new(1920, 1080), 640),
            Size::new(640, 360)
        );
        assert_eq!(
            preview_size(Size::new(1080, 1920), 960),
            Size::new(540, 960)
        );
        assert_eq!(preview_size(Size::new(320, 180), 640), Size::new(320, 180));
        assert_eq!(preview_size(Size::new(4000, 1), 960), Size::new(960, 1));
    }

    #[test]
    fn selections_and_assets_make_other_keys() {
        let assets = BTreeMap::from([("a1".to_string(), "fp1".to_string())]);
        let size = Size::new(640, 360);
        let all = CacheKey::compute(&preview_key_input("h", &assets, None, size));
        let one = CacheKey::compute(&preview_key_input("h", &assets, Some(&["c1".into()]), size));
        let other = BTreeMap::from([("a1".to_string(), "fp2".to_string())]);
        let moved = CacheKey::compute(&preview_key_input("h", &other, None, size));
        assert_ne!(all, one);
        assert_ne!(all, moved);
        assert_eq!(
            preview_file_name(r(7, 60), size, &"0123456789".repeat(7)),
            "7_60-640x360-01234567.webp"
        );
        let plan = json!({ "layers": [{ "source": { "asset": "a1" } }, { "text": "a2" }] });
        let known = BTreeMap::from([
            ("a1".to_string(), "fp1".to_string()),
            ("a3".to_string(), "fp3".to_string()),
        ]);
        assert_eq!(
            plan_assets(&plan, &known),
            BTreeMap::from([("a1".into(), "fp1".into())])
        );
    }
}

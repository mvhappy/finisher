//! The export preflight (6E plan Decision 9): one pure function over the pre-submit facts.
//!
//! [`check`] reads [`PreflightFacts`] (the template, the capability answer, the render facts
//! `fin-node`'s `renderFacts` gathered, the destination and its free space, the layer verdicts
//! `finisherd` holds) and answers every refusal and warning together, so one `fin render
//! --check` says everything that stands in the way. **Every refusal lists all its assets or
//! items**, and the refusals come in a fixed order: template → range → destination →
//! originals → changed → codecs → captions → layers.
//!
//! - **template** (`EXPORT_TEMPLATE_UNSUPPORTED`): the encoder choice (`choose::encoders_for`,
//!   the policy: no `gpu` encoder for an export, no built-in HEVC, never another codec), the
//!   output size (`fit::output_size`) and, for H.264, the level (`fit::h264_level`), merged
//!   into one refusal whose `missing` lists each problem. The level refusal gains the
//!   template's name and, in its `missing` row, the profile and the highest level (`62`); a
//!   level Table A-1 has but no candidate encoder signals (`fit::h264_level_within`: past 5.2
//!   on VideoToolbox) is the same refusal, its row naming the encoders' highest level.
//! - **range** (`INVALID_RANGE`): `jobs::RenderRange::of` over the facts' range.
//! - **destination** (`EXPORT_DESTINATION`): the problem `finisherd` found (`exists`,
//!   `protected`, `notWritable`, `name`) and free space: below [`size_cap`] on the
//!   destination's volume or below twice it on the server-data volume is `space`. One refusal;
//!   `reasons` lists them all, `reason` is the first.
//! - **originals** (`ORIGINALS_MISSING`), **changed** (`ASSET_CHANGED`), **codecs**
//!   (`CODEC_UNAVAILABLE`), **captions** (`CAPTIONS_UNMEASURED`), **layers** (by
//!   `export::severity`): `items.rs`. A proxy never stands in for an original (owner answer 4):
//!   the facts may name the assets that have one, and the refusal says so, nothing more.
//!
//! Warnings: `EXPORT_ASPECT_FIT` when the timeline is letterboxed into the template's frame
//! (Decision 7), and the layer verdicts whose code only warns.

use std::collections::BTreeSet;

use fin_core::{CoreError, Rational};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::choose::{self, CapsView};
use super::facts::RenderFacts;
use super::fit;
use super::template::FormatTemplate;
use crate::backend::Os;
use crate::jobs::{ExportFile, MediaCapabilities, RenderPurpose, RenderRange};
use crate::{Size, VideoCodec};

mod items;

/// What the preflight decides from (Decision 9).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreflightFacts {
    /// The resolved template (first-party, or a content pack's, copied in).
    pub template: FormatTemplate,
    pub purpose: RenderPurpose,
    /// The OS the export runs on (this build's when absent): what the static tables hold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub os: Option<Os>,
    /// The cached `media.capabilities` answer (v2); absent: the static tables.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caps: Option<MediaCapabilities>,
    /// `renderFacts` at the rev the job will render.
    pub render: RenderFacts,
    pub destination: DestinationFact,
    /// Assets with a proxy in the cache: never used by an export, named in its refusal.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub proxies: BTreeSet<String>,
    /// What `finisherd` knows about the range's layers without rendering (6D's template-check
    /// verdicts and the like), each classed by `export::severity`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<LayerFact>,
}

impl PreflightFacts {
    /// The capability answer as the encoder choice reads it.
    pub fn caps_view(&self) -> CapsView<'_> {
        self.caps.as_ref().map_or(CapsView::Static, CapsView::V2)
    }
}

/// Where the export would be written and the room there (Decision 17; `finisherd` checks the
/// rules and measures the volumes).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DestinationFact {
    pub file: ExportFile,
    /// What is wrong with the destination itself, when anything is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<DestinationProblem>,
    /// Free bytes on the destination's volume.
    pub free_bytes: u64,
    /// Free bytes on the server-data volume (the job's `out/`).
    pub server_data_free_bytes: u64,
}

/// `EXPORT_DESTINATION`'s reasons other than `space`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum DestinationProblem {
    /// A file is there and `overwrite` was not asked for.
    Exists,
    /// Inside `.finisher`, `assets/` or the server's data.
    Protected,
    /// The folder cannot be created or written.
    NotWritable,
    /// A separator, a control character or a reserved Windows name.
    Name,
}

impl DestinationProblem {
    fn name(self) -> &'static str {
        match self {
            DestinationProblem::Exists => "exists",
            DestinationProblem::Protected => "protected",
            DestinationProblem::NotWritable => "notWritable",
            DestinationProblem::Name => "name",
        }
    }
}

/// One layer verdict: a skip code an export would meet, for an item or an asset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LayerFact {
    pub code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    /// The code's own details (`reason`, `matte`, `line`, …).
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub details: Map<String, Value>,
}

/// What the preflight answers: empty refusals means the export may be submitted.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PreflightReport {
    pub refusals: Vec<CoreError>,
    pub warnings: Vec<CoreError>,
}

/// The refusals and warnings of `f`, in Decision 9's order.
pub fn check(f: &PreflightFacts) -> PreflightReport {
    let mut r = PreflightReport::default();
    let shape = template(f, &mut r);
    r.refusals.extend(range(f));
    r.refusals.extend(destination(f, shape));
    r.refusals.extend(items::originals(f));
    r.refusals.extend(items::changed(f));
    r.refusals.extend(items::codecs(f));
    r.refusals.extend(items::captions(f));
    let (refuse, warn) = items::layers(f);
    r.refusals.extend(refuse);
    r.warnings.extend(warn);
    merge_same_code(&mut r.refusals);
    merge_same_code(&mut r.warnings);
    r
}

/// Each code once: a layer verdict whose code an earlier check already raised (say finisherd
/// reports `ORIGINALS_MISSING` for a matte) joins that refusal's `assets`/`items` list.
fn merge_same_code(list: &mut Vec<CoreError>) {
    let mut out: Vec<CoreError> = Vec::with_capacity(list.len());
    for e in list.drain(..) {
        match out.iter_mut().find(|o| o.code == e.code) {
            Some(first) => {
                for key in ["assets", "items"] {
                    if let Some(more) = e.details.get(key).and_then(|v| v.as_array()).cloned() {
                        let d = &mut first.details;
                        match d.get_mut(key).and_then(|v| v.as_array_mut()) {
                            Some(rows) => rows.extend(more),
                            None => d[key] = serde_json::Value::Array(more),
                        }
                    }
                }
            }
            None => out.push(e),
        }
    }
    *list = out;
}

/// The largest file an export of `frames` at `rate` and `bps` (video and audio, bits a second)
/// may be (Decision 16): 1.5 × the nominal size, plus 64 MiB for the container and the start.
/// Saturates; a rate that is not positive counts as no duration.
pub fn size_cap(bps: u64, frames: u64, rate: Rational) -> u64 {
    const SLACK: u64 = 64 << 20;
    let (num, den) = match (u128::try_from(rate.num()), u128::try_from(rate.den())) {
        (Ok(n), Ok(d)) if n > 0 && d > 0 => (n, d),
        _ => return SLACK,
    };
    // bytes = bps × (frames / rate) × 1.5 / 8, rounded up.
    let bits = u128::from(bps) * u128::from(frames) * den * 3;
    let bytes = bits.div_ceil(num * 16);
    u64::try_from(bytes).map_or(u64::MAX, |b| b.saturating_add(SLACK))
}

/// An upper bound of [`size_cap`] for an export of `[from, to)` with `t`, from the job's params
/// alone (the commit hook's bound, Decision 16; `prepare` knows the exact cap later): the
/// template's highest video bitrate plus its audio bitrate, over the range's frames at `rate`
/// (the timeline's, which the params carry: `N = ⌈(to − from) × rate⌉`, exactly as the range
/// counts them), so it holds at every positive rate. Without a rate, whole seconds at 1 fps plus
/// one frame: an upper bound only at 1 fps or more (`prepare` refuses params without a rate below
/// that, Task 13 delayed review).
pub fn commit_bound(
    t: &FormatTemplate,
    from: Rational,
    to: Rational,
    rate: Option<Rational>,
) -> u64 {
    let video = match t.video.rc {
        super::template::RcRule::Vbr { bps } => bps,
        super::template::RcRule::VbrPerPixel { max_bps, .. } => max_bps,
    };
    let bps = u64::from(video) + u64::from(t.audio.bitrate);
    if let Some(rate) = rate
        && rate.is_positive()
        && let Ok(range) = RenderRange::of(from, to, rate, to)
    {
        return size_cap(bps, range.frames, rate);
    }
    let span = to.checked_sub(from).unwrap_or_else(|_| Rational::zero());
    let secs = u64::try_from(span.num().max(0))
        .unwrap_or(0)
        .div_ceil(u64::try_from(span.den()).unwrap_or(1).max(1));
    size_cap(bps, secs.saturating_add(1), Rational::from_int(1))
}

/// The total bitrate (video and audio), when the template admits the timeline.
#[derive(Debug, Clone, Copy)]
struct Shape {
    bps: u64,
}

fn template(f: &PreflightFacts, r: &mut PreflightReport) -> Option<Shape> {
    let t = &f.template;
    let os = f.os.unwrap_or_else(Os::current);
    let view = f.caps_view();
    let mut errs = Vec::new();
    let chosen = match choose::encoders_for(t, &view, os, f.purpose.encode_purpose()) {
        Ok(c) => Some(c),
        Err(e) => {
            errs.push(e);
            None
        }
    };
    let res = f.render.resolution;
    let timeline = Size::new(res.width, res.height);
    let rate = f.render.range.rate;
    let mut shape = None;
    match fit::output_size(t, timeline) {
        Err(e) => errs.push(e),
        Ok(size) => {
            let video = fit::bitrate(t, size, rate);
            if t.video.codec == VideoCodec::H264 {
                match fit::h264_level(size, rate, video) {
                    Err(e) => errs.push(level_refusal(t, e, fit::H264_MAX_LEVEL)),
                    Ok(level) => {
                        let backends: Vec<&str> = (chosen.iter())
                            .flat_map(|c| c.video.candidates.iter())
                            .map(|c| c.backend.as_str())
                            .collect();
                        if let Err(e) = fit::h264_level_within(level, &backends) {
                            let top = e.details["missing"][0]["level"].clone();
                            errs.push(level_refusal(t, e, top));
                        }
                    }
                }
            }
            let vp = fit::fit_inside(timeline, size);
            if vp.has_bars() {
                r.warnings.push(aspect_fit(t, timeline, &vp));
            }
            shape = Some(Shape {
                bps: u64::from(video) + u64::from(t.audio.bitrate),
            });
        }
    }
    r.refusals.extend(merge(errs));
    shape
}

/// A level refusal with the template's name, its profile and the highest level `top`.
fn level_refusal(t: &FormatTemplate, mut e: CoreError, top: impl Into<Value>) -> CoreError {
    e.details["template"] = json!(t.name);
    if let Some(row) = e.details["missing"].get_mut(0) {
        row["profile"] = json!(t.video.profile);
        row["level"] = top.into();
    }
    e.message = format!("{}: {}", t.name, e.message);
    e
}

/// The template's refusals as one: the first's reason and details, every `missing` row, every
/// message and fix.
fn merge(errs: Vec<CoreError>) -> Option<CoreError> {
    let mut it = errs.into_iter();
    let mut first = it.next()?;
    let mut fixes: Vec<String> = first.fix.take().into_iter().collect();
    for e in it {
        if let (Some(rows), Some(more)) = (
            first.details["missing"].as_array_mut(),
            e.details["missing"].as_array(),
        ) {
            rows.extend(more.iter().cloned());
        }
        if first.details.get("offer").is_none()
            && let Some(o) = e.details.get("offer")
        {
            first.details["offer"] = o.clone();
        }
        first.message = format!("{}; {}", first.message, e.message);
        if let Some(fx) = e.fix
            && !fixes.contains(&fx)
        {
            fixes.push(fx);
        }
    }
    first.fix = (!fixes.is_empty()).then(|| fixes.join("; "));
    Some(first)
}

fn aspect_fit(t: &FormatTemplate, timeline: Size, vp: &fit::Viewport) -> CoreError {
    CoreError::new(
        "EXPORT_ASPECT_FIT",
        format!(
            "the {}x{} timeline is drawn at {}x{} inside {}'s {}x{} frame, with black bars",
            timeline.width,
            timeline.height,
            vp.width,
            vp.height,
            t.name,
            vp.frame.width,
            vp.frame.height
        ),
    )
    .with_details(json!({
        "timeline": [timeline.width, timeline.height],
        "template": [vp.frame.width, vp.frame.height],
        "viewport": { "x": vp.x, "y": vp.y, "width": vp.width, "height": vp.height },
    }))
    .with_fix("export with a template of the timeline's aspect to fill the frame")
}

fn range(f: &PreflightFacts) -> Option<CoreError> {
    let r = &f.render.range;
    RenderRange::of(r.from, r.to, r.rate, r.end).err()
}

fn destination(f: &PreflightFacts, shape: Option<Shape>) -> Option<CoreError> {
    let d = &f.destination;
    let mut reasons: Vec<&str> = d
        .problem
        .map(DestinationProblem::name)
        .into_iter()
        .collect();
    let mut space = Vec::new();
    if let Some(s) = shape {
        let cap = size_cap(s.bps, f.render.range.frames, f.render.range.rate);
        let need = [
            ("destination", d.free_bytes, cap),
            (
                "serverData",
                d.server_data_free_bytes,
                cap.saturating_mul(2),
            ),
        ];
        for (volume, free, needed) in need {
            if free < needed {
                space.push(json!({ "volume": volume, "free": free, "needed": needed }));
            }
        }
        if !space.is_empty() {
            reasons.push("space");
        }
    }
    let first = *reasons.first()?;
    let file = d
        .file
        .path
        .as_deref()
        .or(d.file.name.as_deref())
        .unwrap_or("the export");
    let says = |reason: &str| match reason {
        "exists" => format!("{file} exists"),
        "protected" => format!("{file} is in a folder an export may not write"),
        "notWritable" => format!("{file}'s folder cannot be created or written"),
        "name" => format!("{file} is not a usable file name"),
        _ => "there is not enough free space for the export".to_string(),
    };
    let fix = |reason: &str| match reason {
        "exists" => "pass --overwrite to replace it, or name another file with --out",
        "protected" => "export outside .finisher, assets/ and the server's data folder",
        "notWritable" => "name a folder that can be created and written with --out",
        "name" => {
            "name a file ending in .mp4 without separators, control characters or a reserved Windows name"
        }
        _ => "free space on that volume, or export a shorter range (--from, --to)",
    };
    let mut details = json!({ "reason": first, "reasons": reasons, "file": d.file });
    if !space.is_empty() {
        details["space"] = json!(space);
    }
    let message = reasons
        .iter()
        .map(|r| says(r))
        .collect::<Vec<_>>()
        .join("; ");
    let fixes = reasons
        .iter()
        .map(|r| fix(r))
        .collect::<Vec<_>>()
        .join("; ");
    Some(
        CoreError::new("EXPORT_DESTINATION", message)
            .with_details(details)
            .with_fix(fixes),
    )
}

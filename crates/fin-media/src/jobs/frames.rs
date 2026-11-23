//! `media.frames` v1's types (plan 6B-2 Task 15, Decisions 13–17; sub-project 6 spec §3.3,
//! §7.2 `frames`): an analysis frame feed of an original, `rgb8` or `gray8` at `maxSide`, at
//! times, a stride or a rate, computed on the GPU (owner decision OD4) and keyed by the GPU's
//! identity. The pure layout, sampling and index are [`crate::frames`]; the kind is
//! `fin-workers`' `media/frames.rs` and the host's `media.frames` (Task 16).
//!
//! - **Pixels** (Decision 13): the compositor's colour path (ingest, tone mapping, gamut) and
//!   its filtered downscale, then the scaled R′G′B′ (Rec.709 primaries, display-encoded: the
//!   working space, which spec §10.1 treats as sRGB's encoding) clamped and rounded to 8 bits,
//!   full range; `gray8` is its BT.709 luma `0.2126 R′ + 0.7152 G′ + 0.0722 B′` in the same
//!   shader, full range. Upright: the source's rotation applied.
//! - **Not cross-machine deterministic** (OD4): T1 against the CPU reference on any adapter,
//!   byte-repeatable on one adapter and driver; hence [`FeedGpu`] in the key (Decision 14), so
//!   a feed made on another GPU or driver is another entry.
//! - **Originals only** (Decision 15): the key carries the original's decoder class, never a
//!   proxy's; an offline original is `ORIGINALS_MISSING`.
//! - **Key** (Decision 16): `{fingerprint, recipe: frames, recipeVersion: 1, params
//!   {feedVersion, maxSide, format, sample, range?, gpu}, renderVersion, decoderClass}`.
//! - **Items:** one per chunk (`"0"`, `"1"`, …); the host plans the frame count
//!   ([`plan_frames`]), so the items are known before the job runs.

use fin_core::{CoreError, Rational};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::ToneMapped;
use super::invalid;
use super::proxy::{decoder_for, no_decoder};
use crate::backend::VendorClass;
use crate::cache::{CacheKey, FRAMES, KeyInput};
use crate::colour::{Primaries, Range, Transfer};
use crate::format::VideoCodec;
pub use crate::frames::gpu::FeedGpu;
use crate::frames::{
    ChunkLayout, DEFAULT_FEED_SIDE, FEED_VERSION, MAX_FEED_FPS, MAX_FEED_SIDE, MAX_FEED_TIMES,
    MIN_FEED_SIDE, feed_size, sample_count,
};
use crate::info::{Rotation, Size};

/// A feed's pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub enum FeedFormat {
    /// R′, G′, B′ per pixel.
    #[serde(rename = "rgb8")]
    Rgb8,
    /// BT.709 luma per pixel.
    #[serde(rename = "gray8")]
    Gray8,
}

impl FeedFormat {
    pub fn bytes_per_pixel(self) -> u32 {
        match self {
            FeedFormat::Rgb8 => 3,
            FeedFormat::Gray8 => 1,
        }
    }
}

/// Which frames a feed holds ([`crate::frames`]' sampling rules).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum FramesSample {
    /// The frame `frame_at` shows at each time (source seconds, ≥ 0, at most 4,096).
    Times { times: Vec<Rational> },
    /// Every `every_frames`-th presented frame (≥ 1), from the first.
    Stride { every_frames: u32 },
    /// `fps` times a second (0 < `fps` ≤ 60), through `frame_at`.
    Rate { fps: Rational },
}

/// A span of source seconds `[start, end)` (rates only).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FramesRange {
    pub start: Rational,
    pub end: Rational,
}

/// The original a feed is made of: a project asset through the job's manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FramesSource {
    /// Its content fingerprint (the manifest's must be this, else `ASSET_CHANGED`).
    pub fingerprint: String,
    pub asset: String,
}

/// `media.frames` v1's params: the feed of `source` the cache knows as `key`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FramesParams {
    pub source: FramesSource,
    pub sample: FramesSample,
    pub max_side: u16,
    pub format: FeedFormat,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "FramesRange")]
    pub range: Option<FramesRange>,
    /// The GPU the host keyed the feed for; the worker fails `GPU_UNAVAILABLE {reason:
    /// adapterChanged, actual}` before writing anything when its own differs.
    pub gpu: FeedGpu,
    /// The vendor class the host expects the original's decoder to have (part of the key).
    pub decoder_class: VendorClass,
    /// The original's display size (`MediaInfo.video.display`), which the feed's size comes
    /// from ([`feed_size`]); the worker checks it against its source.
    pub display: Size,
    /// The feed frames the host planned ([`sample_count`]); the items follow from it.
    pub frames: u32,
    /// The chunks the host planned ([`FramesPlan::chunks`]): the job's items, one each. A rate
    /// that ends before its planned count (at the video's end) leaves the last ones empty.
    pub chunks: u16,
    /// [`frames_key`] of the fields above.
    pub key: String,
    /// The chunks still to make (a retry after a crash); all of them when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Vec<String>")]
    pub only: Option<Vec<String>>,
    /// The project that asked (host only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    pub project_id: Option<String>,
    /// The branch whose head names the asset (`main` when absent). Host only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    pub branch: Option<String>,
}

impl FramesParams {
    /// The key input for an original decoded by a backend of `decoder_class` on `gpu`.
    pub fn key_input(&self, decoder_class: VendorClass, gpu: &FeedGpu) -> KeyInput {
        frames_key_input(
            &self.source.fingerprint,
            self.max_side,
            self.format,
            &self.sample,
            self.range.as_ref(),
            gpu,
            decoder_class,
        )
    }

    /// The feed's size.
    pub fn size(&self) -> Result<Size, CoreError> {
        feed_size(self.display, self.max_side)
    }

    /// The feed's chunk layout.
    pub fn layout(&self) -> Result<ChunkLayout, CoreError> {
        ChunkLayout::of(self.size()?, self.format, self.frames)
    }

    /// The job's items: `"0"`, `"1"`, … one per chunk (none when the params do not check).
    pub fn items(&self) -> Vec<String> {
        chunk_items(self.chunks)
    }

    /// The items this run makes: `only`, or every item.
    pub fn todo(&self) -> Vec<String> {
        self.only.clone().unwrap_or_else(|| self.items())
    }

    /// The checks serde cannot make: `JOB_PARAMS_INVALID {field}`, and `MEDIA_LIMIT` past the
    /// entry's limits.
    pub fn check(&self) -> Result<(), CoreError> {
        let s = &self.source;
        if s.asset.is_empty() || s.asset.len() > 256 {
            return Err(invalid("source.asset", "1 to 256 characters".into()));
        }
        if s.fingerprint.is_empty() || s.fingerprint.len() > 256 {
            return Err(invalid("source.fingerprint", "1 to 256 characters".into()));
        }
        check_request(&self.sample, self.max_side, self.range.as_ref(), &self.gpu)?;
        if self.frames == 0 {
            return Err(invalid("frames", "the sample selects no frame".into()));
        }
        if let FramesSample::Times { times } = &self.sample
            && times.len() != self.frames as usize
        {
            return Err(invalid("frames", "one frame per time".into()));
        }
        CacheKey::parse(&self.key)
            .map_err(|_| invalid("key", "64 lower-case hex digits".into()))?;
        let layout = self.layout()?;
        if layout.chunks != self.chunks {
            return Err(invalid(
                "chunks",
                format!("the plan's {} chunks, not {}", layout.chunks, self.chunks),
            ));
        }
        if let Some(only) = &self.only {
            let all = chunk_items(layout.chunks);
            let mut seen = std::collections::BTreeSet::new();
            if only.iter().any(|i| !all.contains(i) || !seen.insert(i)) {
                return Err(invalid(
                    "only",
                    "each chunk once, and one of the feed's".into(),
                ));
            }
        }
        Ok(())
    }
}

fn chunk_items(chunks: u16) -> Vec<String> {
    (0..chunks).map(|k| k.to_string()).collect()
}

/// The request checks the params and a plan share.
fn check_request(
    sample: &FramesSample,
    max_side: u16,
    range: Option<&FramesRange>,
    gpu: &FeedGpu,
) -> Result<(), CoreError> {
    check_request_fields(sample, max_side, range)?;
    check_gpu(gpu)
}

/// The checks of a `media.frames` request's own fields (`maxSide`, `sample`, `range`) serde
/// cannot make: `JOB_PARAMS_INVALID {field}`, the field named by its JSON path (`sample.rate.fps`),
/// which the params and the RPC's request share.
pub fn check_request_fields(
    sample: &FramesSample,
    max_side: u16,
    range: Option<&FramesRange>,
) -> Result<(), CoreError> {
    if !(MIN_FEED_SIDE..=MAX_FEED_SIDE).contains(&max_side) {
        return Err(invalid(
            "maxSide",
            format!("{MIN_FEED_SIDE} to {MAX_FEED_SIDE}, not {max_side}"),
        ));
    }
    match sample {
        FramesSample::Times { times } => {
            if times.is_empty() || times.len() > MAX_FEED_TIMES {
                return Err(invalid(
                    "sample.times.times",
                    format!("1 to {MAX_FEED_TIMES} times, not {}", times.len()),
                ));
            }
            if times.iter().any(Rational::is_negative) {
                return Err(invalid(
                    "sample.times.times",
                    "a time is not before 0".into(),
                ));
            }
        }
        FramesSample::Stride { every_frames } => {
            if *every_frames == 0 {
                return Err(invalid("sample.stride.everyFrames", "at least 1".into()));
            }
        }
        FramesSample::Rate { fps } => {
            if !fps.is_positive() || *fps > Rational::from_int(MAX_FEED_FPS) {
                return Err(invalid(
                    "sample.rate.fps",
                    format!("above 0 and at most {MAX_FEED_FPS}, not {fps}"),
                ));
            }
        }
    }
    if let Some(r) = range {
        if !matches!(sample, FramesSample::Rate { .. }) {
            return Err(invalid("range", "a range is taken with a rate only".into()));
        }
        if r.start.is_negative() || r.end <= r.start {
            return Err(invalid("range", "0 ≤ start < end".into()));
        }
    }
    Ok(())
}

/// The GPU identity's checks (host-filled: never a client's field).
fn check_gpu(gpu: &FeedGpu) -> Result<(), CoreError> {
    let hex = gpu.driver_id.len() == 16
        && gpu
            .driver_id
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    if !hex {
        return Err(invalid(
            "gpu.driverId",
            "the adapter's driver identity (16 lower-case hex digits); re-probe the GPU".into(),
        ));
    }
    if gpu.backend.is_empty() || gpu.backend.len() > 32 {
        return Err(invalid("gpu.backend", "1 to 32 characters".into()));
    }
    if gpu.name.len() > 256 {
        return Err(invalid("gpu.name", "at most 256 characters".into()));
    }
    Ok(())
}

/// The key params of a feed (module docs).
pub fn frames_key_params(
    max_side: u16,
    format: FeedFormat,
    sample: &FramesSample,
    range: Option<&FramesRange>,
    gpu: &FeedGpu,
) -> Value {
    let mut p = json!({
        "feedVersion": FEED_VERSION,
        "maxSide": max_side,
        "format": format,
        "sample": sample,
        "gpu": gpu,
    });
    if let Some(r) = range {
        p["range"] = json!(r);
    }
    p
}

/// The key input of a feed.
pub fn frames_key_input(
    fingerprint: &str,
    max_side: u16,
    format: FeedFormat,
    sample: &FramesSample,
    range: Option<&FramesRange>,
    gpu: &FeedGpu,
    decoder_class: VendorClass,
) -> KeyInput {
    KeyInput::new(
        fingerprint,
        FRAMES,
        frames_key_params(max_side, format, sample, range, gpu),
        decoder_class,
    )
}

/// The cache key of a feed.
pub fn frames_key(
    fingerprint: &str,
    max_side: u16,
    format: FeedFormat,
    sample: &FramesSample,
    range: Option<&FramesRange>,
    gpu: &FeedGpu,
    decoder_class: VendorClass,
) -> CacheKey {
    CacheKey::compute(&frames_key_input(
        fingerprint,
        max_side,
        format,
        sample,
        range,
        gpu,
        decoder_class,
    ))
}

/// What the host plans a `media.frames` job from: the request, the GPU identity of the
/// capability report, and the original's probe.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FramesPlanRequest {
    pub fingerprint: String,
    pub sample: FramesSample,
    /// [`DEFAULT_FEED_SIDE`] when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "u16")]
    pub max_side: Option<u16>,
    /// `rgb8` when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "FeedFormat")]
    pub format: Option<FeedFormat>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "FramesRange")]
    pub range: Option<FramesRange>,
    pub gpu: FeedGpu,
    /// The original's video codec and the report's backends for it, in the order tried.
    pub source_codec: VideoCodec,
    pub decoders: Vec<String>,
    /// `MediaInfo.video.display`, `.frames` and `MediaInfo.duration`.
    pub display: Size,
    pub source_frames: u64,
    pub duration: Rational,
}

/// What the plan answers: the params' planned fields and the job's items.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FramesPlan {
    pub key: String,
    pub decoder: String,
    pub decoder_class: VendorClass,
    pub max_side: u16,
    pub format: FeedFormat,
    pub width: u16,
    pub height: u16,
    pub frames: u32,
    pub chunks: u16,
    pub items: Vec<String>,
}

/// Plans a `media.frames` job (the host's half of the key): `JOB_PARAMS_INVALID` for a
/// request the params would refuse, `CODEC_UNAVAILABLE {direction: decode}` when no listed
/// backend decodes the original, `MEDIA_LIMIT` past the entry's limits.
pub fn plan_frames(req: FramesPlanRequest) -> Result<FramesPlan, CoreError> {
    let max_side = req.max_side.unwrap_or(DEFAULT_FEED_SIDE);
    let format = req.format.unwrap_or(FeedFormat::Rgb8);
    check_request(&req.sample, max_side, req.range.as_ref(), &req.gpu)?;
    let Some(b) = decoder_for(req.source_codec, &req.decoders) else {
        return Err(no_decoder(req.source_codec));
    };
    let frames = sample_count(
        &req.sample,
        req.range.as_ref(),
        req.source_frames,
        req.duration,
    )?;
    if frames == 0 {
        return Err(invalid("sample", "the sample selects no frame".into()));
    }
    let size = feed_size(req.display, max_side)?;
    let layout = ChunkLayout::of(size, format, frames)?;
    let key = frames_key(
        &req.fingerprint,
        max_side,
        format,
        &req.sample,
        req.range.as_ref(),
        &req.gpu,
        b.class,
    );
    Ok(FramesPlan {
        key: key.to_string(),
        decoder: b.name.to_string(),
        decoder_class: b.class,
        max_side,
        format,
        width: size.width as u16,
        height: size.height as u16,
        frames,
        chunks: layout.chunks,
        items: chunk_items(layout.chunks),
    })
}

/// The backend that decoded the original, and its class.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DecoderUsed {
    pub backend: String,
    pub class: VendorClass,
}

/// What `media.frames` v1 answers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FramesResult {
    pub key: String,
    pub width: u16,
    pub height: u16,
    pub frames: u32,
    pub chunks: u16,
    /// Requested times not shown from inside the video ([`crate::frames::out_of_range`]).
    pub out_of_range: u32,
    pub decoder: DecoderUsed,
    pub gpu: FeedGpu,
    /// An HDR source was tone-mapped to SDR.
    pub tone_mapped: bool,
}

/// A feed's colour: always Rec.709 primaries, sRGB-encoded, full range (Decision 13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FeedColour {
    pub primaries: Primaries,
    pub transfer: Transfer,
    pub range: Range,
}

impl FeedColour {
    /// The one colour a feed of this version has.
    pub const FEED: FeedColour = FeedColour {
        primaries: Primaries::Bt709,
        transfer: Transfer::Srgb,
        range: Range::Full,
    };
}

/// `feed.json` (module docs of [`crate::frames`]): the facts of a feed a reader needs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FeedMeta {
    /// [`FEED_VERSION`].
    pub version: u32,
    pub width: u16,
    pub height: u16,
    pub format: FeedFormat,
    pub colour: FeedColour,
    pub frames: u32,
    /// Frames in every chunk but the last.
    pub chunk_frames: u32,
    /// Requested times not shown from inside the video ([`crate::frames::out_of_range`]).
    pub out_of_range: u32,
    /// The source's rotation, applied to every frame (frames are upright).
    pub rotation_applied: Rotation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "ToneMapped")]
    pub tone_mapped: Option<ToneMapped>,
    pub decoder: DecoderUsed,
    pub gpu: FeedGpu,
}

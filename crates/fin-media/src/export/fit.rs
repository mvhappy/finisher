//! The export's output size, the frame fit, bitrates and H.264 levels (6E plan Decisions 3, 7).
//!
//! Integer maths only (`scripts/check-eval-floats.mjs` refuses any float type here): sizes and
//! offsets are exact, so the letterbox and the T5 oracle place the picture identically.
//!
//! - [`fit_inside`]: the timeline is drawn at the largest even size of its own aspect inside the
//!   template's frame (each side the nearest even number to the exact scaled length), centred,
//!   with even offsets so the NV12 chroma sites align. Equal aspects, to within one pixel after
//!   rounding, have no bars.
//! - [`aspect_fit_warning`]: `EXPORT_ASPECT_FIT` for a fit with bars, in one shape.
//! - [`output_size`]: a fixed template's size, or the timeline's rounded down to even; 64–8192
//!   each way (AV1 needs even sizes of at least 64).
//! - [`bitrate`]: a VBR target, or `bppMilli / 1000 × width × height × rate` clamped.
//! - [`h264_level`]: the smallest level of ITU-T H.264 Table A-1 whose MaxFS, MaxMBPS and MaxBR
//!   (High: `cpbBrVclFactor` 1250) admit the frame, its macroblock rate and the bitrate.
//! - [`h264_peak`]: an H.264 export's peak bitrate over one second (6E Task 20: VideoToolbox's
//!   data-rate limit), 1.5 × the average and never past the level's MaxBR.
//! - [`H264Level::max_bitrate`] and [`H264Level::max_cpb`]: a level's hypothetical reference
//!   decoder (High: × 1250), which `fin_codecs::fit` holds an export's measured stream to.
//! - [`h264_level_within`]: a level no candidate encoder signals is a level refusal
//!   (VideoToolbox names High 3.0 to 5.2 only, [`h264_ceiling`]).

use fin_core::{CoreError, Rational};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::template::{FormatTemplate, RcRule, SizeRule};
use crate::Size;
use crate::jobs::Profile;

/// Where the rendered picture sits in the template's frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Viewport {
    /// The template's frame (the encoded size).
    pub frame: Size,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Viewport {
    /// Whether black bars surround the picture (`EXPORT_ASPECT_FIT`).
    pub fn has_bars(&self) -> bool {
        (self.width, self.height) != (self.frame.width, self.frame.height)
    }

    /// The picture's size (what the plan is rendered at).
    pub fn picture(&self) -> Size {
        Size {
            width: self.width,
            height: self.height,
        }
    }
}

/// The even number nearest to `num / den` (halves round up), at least 2.
fn nearest_even(num: u64, den: u64) -> u32 {
    // round(num / (2·den)) · 2.
    let halves = (num + den) / (2 * den);
    u32::try_from((halves * 2).max(2)).unwrap_or(u32::MAX - 1)
}

/// The largest even picture of `timeline`'s aspect inside `frame`, centred with even offsets.
/// `frame` is even (a template size); a degenerate timeline (a zero side) fills the frame.
pub fn fit_inside(timeline: Size, frame: Size) -> Viewport {
    let (tw, th) = (u64::from(timeline.width), u64::from(timeline.height));
    let (fw, fh) = (u64::from(frame.width), u64::from(frame.height));
    let (width, height) = if tw == 0 || th == 0 {
        (frame.width, frame.height)
    } else if tw * fh >= th * fw {
        // As wide as the frame or wider: full width.
        (frame.width, nearest_even(fw * th, tw).min(frame.height))
    } else {
        (nearest_even(fh * tw, th).min(frame.width), frame.height)
    };
    let centre = |outer: u32, inner: u32| ((outer - inner) / 2) & !1;
    Viewport {
        frame,
        x: centre(frame.width, width),
        y: centre(frame.height, height),
        width,
        height,
    }
}

/// The warning `EXPORT_ASPECT_FIT {timeline: [w, h], frame: [w, h], template, viewport}` when
/// `vp` (the fit of `timeline` into `template`'s frame) has bars; the one constructor, so the
/// worker's report and the preflight say it alike.
pub fn aspect_fit_warning(timeline: Size, vp: &Viewport, template: &str) -> Option<CoreError> {
    let f = vp.frame;
    vp.has_bars().then(|| {
        CoreError::new(
            "EXPORT_ASPECT_FIT",
            format!(
                "the {}x{} timeline is fitted into {template}'s {}x{} frame on black bars",
                timeline.width, timeline.height, f.width, f.height
            ),
        )
        .with_details(json!({
            "timeline": [timeline.width, timeline.height],
            "frame": [f.width, f.height],
            "template": template,
            "viewport": { "x": vp.x, "y": vp.y, "width": vp.width, "height": vp.height },
        }))
    })
}

const MIN_SIDE: u32 = 64;
const MAX_SIDE: u32 = 8192;

/// `EXPORT_TEMPLATE_UNSUPPORTED` for one reason, with the template's name and its video codec.
fn unsupported(
    t: Option<&FormatTemplate>,
    reason: &str,
    message: String,
    extra: serde_json::Value,
) -> CoreError {
    let codec = t.map_or(json!("h264"), |t| json!(t.video.codec));
    let mut details = json!({
        "reason": reason,
        "missing": [{ "codec": codec, "direction": "encode", "reason": reason }],
    });
    if let Some(t) = t {
        details["template"] = json!(t.name);
    }
    if let (Some(d), Some(x)) = (details.as_object_mut(), extra.as_object()) {
        d.extend(x.clone());
    }
    CoreError::new("EXPORT_TEMPLATE_UNSUPPORTED", message).with_details(details)
}

/// The encoded size: the template's fixed size, or the timeline's rounded down to even.
pub fn output_size(t: &FormatTemplate, timeline: Size) -> Result<Size, CoreError> {
    let size = match t.video.size {
        SizeRule::Fixed { width, height } => Size { width, height },
        SizeRule::Timeline => Size {
            width: timeline.width & !1,
            height: timeline.height & !1,
        },
    };
    let side = MIN_SIDE..=MAX_SIDE;
    if !side.contains(&size.width) || !side.contains(&size.height) {
        return Err(unsupported(
            Some(t),
            "size",
            format!(
                "{} cannot export {}x{}: each side must be an even {MIN_SIDE}–{MAX_SIDE}",
                t.name, size.width, size.height
            ),
            json!({ "size": [size.width, size.height] }),
        )
        .with_fix(
            "export a timeline of at least 64 × 64 pixels, or a template with a fixed size",
        ));
    }
    Ok(size)
}

/// The video bitrate for `size` at `rate` (b/s).
pub fn bitrate(t: &FormatTemplate, size: Size, rate: Rational) -> u32 {
    match t.video.rc {
        RcRule::Vbr { bps } => bps,
        RcRule::VbrPerPixel {
            bpp_milli,
            min_bps,
            max_bps,
        } => {
            let (num, den) = rate_parts(rate);
            let pixels = u128::from(size.width) * u128::from(size.height);
            let bps = u128::from(bpp_milli) * pixels * num / (1000 * den);
            // `max(min).min(max)`, not `clamp`: a template that skipped `validate` (deserialised in a
            // worker) may have `min > max`, and `clamp` panics on it.
            let clamped = bps.max(u128::from(min_bps)).min(u128::from(max_bps));
            u32::try_from(clamped).unwrap_or(max_bps)
        }
    }
}

/// A positive rate as `(num, den)`; a non-positive rate counts as 0 frames a second.
fn rate_parts(rate: Rational) -> (u128, u128) {
    match (u128::try_from(rate.num()), u128::try_from(rate.den())) {
        (Ok(n), Ok(d)) if d > 0 => (n, d),
        _ => (0, 1),
    }
}

/// An H.264 level as its `level_idc` (10 × the level: 40 is 4.0, 42 is 4.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct H264Level {
    pub idc: u8,
}

impl std::fmt::Display for H264Level {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}", self.idc / 10, self.idc % 10)
    }
}

/// ITU-T H.264 Table A-1: `(level_idc, MaxMBPS, MaxFS, MaxBR in cpbBrVclFactor bit/s units)`.
/// Level 1b is left out (the next row, 1.1, admits everything it does for High).
const LEVELS: [(u8, u64, u64, u64); 19] = [
    (10, 1_485, 99, 64),
    (11, 3_000, 396, 192),
    (12, 6_000, 396, 384),
    (13, 11_880, 396, 768),
    (20, 11_880, 396, 2_000),
    (21, 19_800, 792, 4_000),
    (22, 20_250, 1_620, 4_000),
    (30, 40_500, 1_620, 10_000),
    (31, 108_000, 3_600, 14_000),
    (32, 216_000, 5_120, 20_000),
    (40, 245_760, 8_192, 20_000),
    (41, 245_760, 8_192, 50_000),
    (42, 522_240, 8_704, 50_000),
    (50, 589_824, 22_080, 135_000),
    (51, 983_040, 36_864, 240_000),
    (52, 2_073_600, 36_864, 240_000),
    (60, 4_177_920, 139_264, 240_000),
    (61, 8_355_840, 139_264, 480_000),
    (62, 16_711_680, 139_264, 800_000),
];

/// High profile's `cpbBrVclFactor` (Table A-2): MaxBR counts in units of 1250 bit/s there.
const HIGH_BR_FACTOR: u64 = 1250;

/// `cpbBrVclFactor` of an H.264 profile, the units of Table A-1's MaxBR and MaxCPB (review B2;
/// H.264 (06/2026) Table A-2 for the High family, A.3.1 (i) for Baseline, Main and Extended:
/// 1000). A profile that is not H.264's counts as High.
pub fn cpb_br_vcl_factor(profile: Profile) -> u64 {
    match profile {
        Profile::Baseline | Profile::Main => 1000,
        Profile::High10 => 3000,
        Profile::High422 => 4000,
        _ => HIGH_BR_FACTOR,
    }
}

impl H264Level {
    /// The level's MaxBR in bit/s for `profile` (Table A-1 × [`cpb_br_vcl_factor`]); `None` for
    /// an `idc` the table has no row for.
    pub fn max_bitrate(self, profile: Profile) -> Option<u64> {
        (LEVELS.iter())
            .find(|l| l.0 == self.idc)
            .map(|l| l.3 * cpb_br_vcl_factor(profile))
    }

    /// The level's MaxMBPS (macroblocks a second, Table A-1).
    pub fn max_mbps(self) -> Option<u64> {
        LEVELS.iter().find(|l| l.0 == self.idc).map(|l| l.1)
    }

    /// The level's MinCR (Table A-1).
    pub fn min_cr(self) -> Option<u64> {
        MIN_CR.iter().find(|l| l.0 == self.idc).map(|l| l.1)
    }

    /// The denominator of the frame-rate limit fR of A.3 for a frame: 300 at levels 6, 6.1 and
    /// 6.2, else 172 (Finisher's exports are progressive).
    pub fn fr_frames_per_second(self) -> u64 {
        if self.idc >= 60 { 300 } else { 172 }
    }

    /// The level's MaxCPB in bits for `profile` (Table A-1 × [`cpb_br_vcl_factor`]): the coded
    /// picture buffer of its hypothetical reference decoder (6E Task 33); `None` as
    /// [`Self::max_bitrate`].
    pub fn max_cpb(self, profile: Profile) -> Option<u64> {
        (MAX_CPB.iter())
            .find(|l| l.0 == self.idc)
            .map(|l| l.1 * cpb_br_vcl_factor(profile))
    }
}

/// ITU-T H.264 Table A-1's MaxCPB per `level_idc`, in cpbBrVclFactor bit units (the rows of
/// [`LEVELS`]).
const MAX_CPB: [(u8, u64); 19] = [
    (10, 175),
    (11, 500),
    (12, 1_000),
    (13, 2_000),
    (20, 2_000),
    (21, 4_000),
    (22, 4_000),
    (30, 10_000),
    (31, 14_000),
    (32, 20_000),
    (40, 25_000),
    (41, 62_500),
    (42, 62_500),
    (50, 135_000),
    (51, 240_000),
    (52, 240_000),
    (60, 240_000),
    (61, 480_000),
    (62, 800_000),
];

/// Table A-1's MinCR per `level_idc` (H.264 (06/2026)): the minimum compression ratio that bounds
/// each access unit's size (A.3.1 c and d, A.3.3 i and j).
const MIN_CR: [(u8, u64); 19] = [
    (10, 2),
    (11, 2),
    (12, 2),
    (13, 2),
    (20, 2),
    (21, 2),
    (22, 2),
    (30, 2),
    (31, 4),
    (32, 4),
    (40, 4),
    (41, 2),
    (42, 2),
    (50, 2),
    (51, 2),
    (52, 2),
    (60, 2),
    (61, 2),
    (62, 2),
];

/// Whether MinCR bounds `profile`'s access units: Baseline, Main and Extended (A.3.1 c, d) and
/// High (A.3.3 i, j); not High 10, High 4:2:2 or the 4:4:4 profiles (A.3.3 notes 3 and 4).
pub fn min_cr_applies(profile: Profile) -> bool {
    matches!(profile, Profile::Baseline | Profile::Main | Profile::High)
}

/// Every level of Table A-1 (but 1b), lowest first.
pub fn h264_levels() -> impl Iterator<Item = H264Level> {
    LEVELS.iter().map(|l| H264Level { idc: l.0 })
}

/// An H.264 export's peak bitrate at the average `bps` and `level`, over any one second:
/// 1.5 × `bps` (headroom for hard frames around a VBR average), never past the level's MaxBR,
/// so the stream stays within the level it signals.
pub fn h264_peak(level: H264Level, bps: u32, profile: Profile) -> u64 {
    let peak = u64::from(bps) * 3 / 2;
    level.max_bitrate(profile).map_or(peak, |max| peak.min(max))
}

/// The highest H.264 level (`level_idc`): Table A-1 ends at 6.2.
pub const H264_MAX_LEVEL: u8 = 62;

/// The highest H.264 level an export's mux writes when its stream breaks the level its record
/// signals (6E Task 35, owner decision 2026-11-28): 5.1, the highest Microsoft's H.264 decoder
/// documents. A record that already signals more is held to its own level.
pub const H264_EXPORT_CEILING: H264Level = H264Level { idc: 51 };

/// `LEVEL_RAISED {derived, written, limit}` when the export's mux `written` a level above the
/// one its template `derived` (`limit`: the derived level's limit the stream broke, `hrd` or
/// `minCr`; `record` when the encoder's record signalled more itself); `None` otherwise.
pub fn level_raised_warning(
    derived: H264Level,
    written: H264Level,
    limit: &str,
) -> Option<CoreError> {
    (written > derived).then(|| {
        // `record`: the encoder signalled more itself, and nothing was measured against the
        // derived level (review of 6E Task 35).
        let message = if limit == "record" {
            format!(
                "the export's H.264 encoder signals level {written}, above the {derived} its \
                 template derives; the stream is held to {written}"
            )
        } else {
            format!(
                "the export's H.264 stream breaks level {derived}, which its template derives \
                 ({limit}), so it signals {written}, the smallest level it fits"
            )
        };
        CoreError::new("LEVEL_RAISED", message)
        .with_details(json!({
            "derived": derived.to_string(),
            "written": written.to_string(),
            "limit": limit,
        }))
        .with_fix(format!(
            "to keep level {derived}, export at a lower bitrate or from less grainy footage, or \
             with `av1-web`"
        ))
    })
}

/// The highest H.264 level (`level_idc`) encoder `backend` signals: VideoToolbox names High
/// 3.0 to 5.2 only (6E Task 20; a level past it fails at open); any other, [`H264_MAX_LEVEL`].
pub fn h264_ceiling(backend: &str) -> u8 {
    match backend {
        "videotoolbox" => 52,
        _ => H264_MAX_LEVEL,
    }
}

/// `level` against the encoders an export may try (`backends`, by `fin_media::backend` name):
/// a level refusal when none of them signals it, its `missing` row naming the highest level
/// one does and `needs` the export's. No candidates is not this check's refusal.
pub fn h264_level_within(level: H264Level, backends: &[&str]) -> Result<(), CoreError> {
    let Some(top) = backends.iter().map(|b| h264_ceiling(b)).max() else {
        return Ok(());
    };
    if level.idc <= top {
        return Ok(());
    }
    let mut e = unsupported(
        None,
        "level",
        format!(
            "{} signals H.264 up to level {}; this export needs {level}",
            backends.join(", "),
            H264Level { idc: top }
        ),
        json!({ "needs": level.idc, "backends": backends }),
    )
    .with_fix("export a smaller size or a lower rate, or with `av1-web`");
    e.details["missing"][0]["level"] = json!(top);
    Err(e)
}

/// The smallest H.264 level (High profile) for `size` at `rate` and `bps`.
pub fn h264_level(
    size: Size,
    rate: Rational,
    bps: u32,
    profile: Profile,
) -> Result<H264Level, CoreError> {
    let (w_mb, h_mb) = (
        u64::from(size.width.div_ceil(16)),
        u64::from(size.height.div_ceil(16)),
    );
    let fs = w_mb * h_mb;
    let (num, den) = rate_parts(rate);
    for (idc, max_mbps, max_fs, max_br) in LEVELS {
        // A.3.1: the frame within MaxFS, each side within √(8 · MaxFS) macroblocks, the
        // macroblock rate within MaxMBPS (exact: fs · rate ≤ MaxMBPS), the bitrate within MaxBR.
        let fits = fs <= max_fs
            && w_mb * w_mb <= 8 * max_fs
            && h_mb * h_mb <= 8 * max_fs
            && u128::from(fs) * num <= u128::from(max_mbps) * den
            && u64::from(bps) <= max_br * cpb_br_vcl_factor(profile);
        if fits {
            return Ok(H264Level { idc });
        }
    }
    Err(unsupported(
        None,
        "level",
        format!(
            "no H.264 level admits {}x{} at {}/{} fps and {bps} b/s (level 6.2 is the highest)",
            size.width,
            size.height,
            rate.num(),
            rate.den()
        ),
        json!({ "size": [size.width, size.height], "bps": bps }),
    )
    .with_fix("export a smaller size, a lower rate or bitrate, or with `av1-web`"))
}

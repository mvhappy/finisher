//! SVG image layers' rasters for `media.look` (6D Decision 13, Task 14). **A look draws an SVG
//! only with a passing `media.svgCheck` of the same bytes** (owner decision 2026-11-15): the host
//! lists the passing checks of the manifest's SVG assets in `in/svg-checks.json`
//! (`fin_media::jobs::SvgChecks`), and an asset whose fingerprint is not listed, or whose bytes'
//! BLAKE3 is not the checked one, is skipped `LAYER_UNAVAILABLE {reason: svgUnchecked}`
//! (retryable only when none is listed: the host starts the check). The check ran [`draw`], the same function, on the
//! same bytes with the same faces (none yet, see Fonts) at the largest raster any look can ask
//! for, in a single-use worker that exited; usvg and resvg are deterministic over their inputs,
//! so this conversion recurses no deeper, and allocates no more than that one did, and a raster
//! here is never larger on either axis than the checked one (it is clamped to it).
//!
//! The manifest's file is opened by the no-follow opener (checked against its recorded size and
//! mtime: a changed file is `ORIGINALS_MISSING {reason: changed}`), **sanitised again** by the
//! one pre-pass (`fin_graphics::svg::sanitise`: defence in depth), converted by
//! `fin-graphics::svg` with the project's pinned faces only, and rasterised at the ladder size
//! of its effective scale (`fit` base box × transform scale × `out / timeline`; Decision 3).
//! Rasters are cached by (checked BLAKE3, raster size) in [`State`]; the parsed tree is not
//! (Decision 14: parsing is cheap, the raster is what is kept).
//!
//! **Fonts.** The picture provider's frame context does not yet carry the project's pins or
//! the worker font cache's bytes, so text is converted against an empty pin set, here and in
//! the check: an SVG's text draws nothing (never a system or fallback face), and its
//! `FONT_UNPINNED` part skip needs a channel the provider does not have yet. When the look gains
//! pinned faces the check must convert with the same faces (and its verdict key name them),
//! or the argument above no longer holds.

use std::io::Read;
use std::sync::Arc;

use fin_compositor::{LayerIssue, Picture, RgbaColour, RgbaPicture, base_box};
use fin_core::eval::Layer;
use fin_core::{CoreError, FontPin};
use fin_media::Size;
use fin_media::jobs::ManifestAsset;
use fin_text::FontBytes;
use serde_json::json;

use super::open_cache::{missing, open_original_in};
use super::pictures::Ctx;

/// The most raster bytes kept (least recently used out first; the newest always stays).
const CACHE_BYTES: usize = 256 * 1024 * 1024;
/// The largest SVG file read (as the probe's whole-file limit).
pub(super) const READ_LIMIT: u64 = 256 * 1024 * 1024;
/// Intrinsic sizes kept, by the checked bytes' BLAKE3.
const SIZES_KEPT: usize = 256;

/// One cached raster.
struct Raster {
    /// The checked bytes' BLAKE3.
    blake3: String,
    size: Size,
    rgba: Vec<u8>,
}

/// What this source keeps between frames and jobs: each SVG's intrinsic size by its checked
/// bytes' BLAKE3 (so the raster size is known before any parse) and its rasters, most recently
/// used first.
#[derive(Default)]
pub(crate) struct State {
    intrinsic: Vec<(String, Size)>,
    rasters: Vec<Raster>,
}

/// No font bytes: what the frame context gives until it carries the pinned faces.
pub(super) struct NoFonts;

impl FontBytes for NoFonts {
    fn get(&self, _: &str) -> Option<Arc<[u8]>> {
        None
    }
}

fn issue(e: CoreError) -> LayerIssue {
    LayerIssue {
        code: e.code.to_string(),
        details: e.details,
    }
}

/// The asset's bytes, read through the no-follow opener.
fn read(asset: &ManifestAsset, ctx: &Ctx<'_>) -> Result<Vec<u8>, LayerIssue> {
    let o = asset
        .original
        .as_ref()
        .ok_or_else(|| missing(&asset.asset, "missing", None))?;
    if o.size > READ_LIMIT {
        return Err(LayerIssue {
            code: "MEDIA_LIMIT".into(),
            details: json!({ "limit": "svgBytes", "value": o.size }),
        });
    }
    let f = open_original_in(o, ctx.confine)
        .map_err(|r| missing(&asset.asset, r.reason, Some(&r.message)))?;
    let mut bytes = Vec::new();
    f.take(READ_LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| missing(&asset.asset, "io", Some(&e.to_string())))?;
    Ok(bytes)
}

/// The pre-pass's facts of `bytes` (`SVG_UNSAFE`, `SVG_INVALID`).
pub(super) fn sanitise(bytes: &[u8]) -> Result<fin_graphics::svg::SvgFacts, CoreError> {
    let text = std::str::from_utf8(bytes).map_err(|_| {
        CoreError::new(
            "SVG_INVALID",
            "the SVG cannot be read: the SVG is not UTF-8",
        )
        .with_details(json!({ "reason": "the SVG is not UTF-8" }))
    })?;
    fin_graphics::svg::sanitise(text)
}

/// **The one conversion and raster** of an SVG, after the pre-pass (`sanitise`) ran on the same
/// bytes in this worker, used by `media.svgCheck` and by the look: `fin_graphics::svg::convert`
/// with `pins`' faces, then `raster` at `size`, both on the conversion's 16 MiB thread (usvg
/// converts and resvg renders recursively). Answers the raster and the font families usvg asked
/// for. A panic is `SVG_INVALID`.
pub(super) fn draw(
    bytes: &[u8],
    size: Size,
    fonts: &dyn FontBytes,
    pins: &[FontPin],
) -> Result<(Vec<u8>, Vec<String>), CoreError> {
    fin_graphics::svg::on_convert_stack(|| {
        let c = fin_graphics::svg::convert(bytes, fonts, pins)?;
        let rgba = fin_graphics::svg::raster(&c.tree, size)?;
        Ok((rgba, c.fonts))
    })
    .unwrap_or_else(|| {
        let reason = "the SVG could not be converted (usvg or resvg failed)";
        Err(
            CoreError::new("SVG_INVALID", format!("the SVG cannot be read: {reason}"))
                .with_details(json!({ "reason": reason })),
        )
    })
}

/// `LAYER_UNAVAILABLE {reason: svgUnchecked}`: no passing `media.svgCheck` of these bytes.
/// `noVerdict` (none listed for the fingerprint) is retryable: the host starts a check for a look
/// that met one. `otherBytes` (the file is not the bytes a listed pass checked) is not: the host
/// lists that pass until the asset's fingerprint changes (plan 6D Decision 29), so a retry meets
/// the same skip, as a template's does (`lotties.rs`).
fn unchecked(asset: &str, why: &str) -> LayerIssue {
    let retryable = why == "noVerdict";
    LayerIssue {
        code: "LAYER_UNAVAILABLE".into(),
        details: json!({ "reason": "svgUnchecked", "asset": asset, "why": why, "retryable": retryable }),
    }
}

/// The scale an SVG of `intrinsic` size is drawn at in the output: its base box over its
/// intrinsic size, times the larger transform scale, times the larger `out / timeline` ratio.
fn effective_scale(intrinsic: Size, l: &Layer, ctx: &Ctx<'_>) -> f64 {
    let fit = base_box(intrinsic, ctx.frame, l.fit).width / f64::from(intrinsic.width.max(1));
    let [sx, sy] = l.transform.scale;
    let out = (f64::from(ctx.out.width) / f64::from(ctx.frame.width.max(1)))
        .max(f64::from(ctx.out.height) / f64::from(ctx.frame.height.max(1)));
    fit * sx.abs().max(sy.abs()) * out
}

pub(super) fn picture<'a>(
    s: &'a mut State,
    ctx: &Ctx<'_>,
    l: &Layer,
) -> Result<Picture<'a>, LayerIssue> {
    let src = l
        .source
        .as_ref()
        .ok_or_else(|| missing(&l.item, "noSource", None))?;
    let asset = ctx
        .manifest
        .asset(&src.asset)
        .ok_or_else(|| missing(&src.asset, "notInManifest", None))?;
    let fp = asset.fingerprint.as_str();
    let check = ctx
        .svg_checks
        .of(fp)
        .ok_or_else(|| unchecked(&src.asset, "noVerdict"))?;
    // The intrinsic size: kept, else from this read's sanitiser run.
    let mut read_now = None;
    // Both caches are keyed by the checked bytes' BLAKE3, so whatever they hold was drawn from
    // the bytes this job's check names.
    let key = check.blake3.as_str();
    let intrinsic = match s.intrinsic.iter().find(|(k, _)| k == key) {
        Some(&(_, size)) => size,
        None => {
            let bytes = read(asset, ctx)?;
            if blake3::hash(&bytes).to_hex().as_str() != check.blake3 {
                return Err(unchecked(&src.asset, "otherBytes"));
            }
            let size = sanitise(&bytes).map_err(issue)?.size;
            if s.intrinsic.len() == SIZES_KEPT {
                s.intrinsic.remove(0);
            }
            s.intrinsic.push((key.to_string(), size));
            read_now = Some(bytes);
            size
        }
    };
    // Never larger than the checked raster on either axis.
    let size = fin_graphics::svg::raster_size(intrinsic, effective_scale(intrinsic, l, ctx));
    let size = Size::new(
        size.width.min(check.raster.width),
        size.height.min(check.raster.height),
    );
    let cached = s
        .rasters
        .iter()
        .position(|r| r.blake3 == key && r.size == size);
    let raster = match cached {
        Some(i) => s.rasters.remove(i),
        None => {
            let bytes = match read_now {
                Some(b) => b,
                None => {
                    let b = read(asset, ctx)?;
                    if blake3::hash(&b).to_hex().as_str() != check.blake3 {
                        return Err(unchecked(&src.asset, "otherBytes"));
                    }
                    sanitise(&b).map_err(issue)?;
                    b
                }
            };
            let (rgba, _) = draw(&bytes, size, &NoFonts, &[]).map_err(issue)?;
            Raster {
                blake3: key.to_string(),
                size,
                rgba,
            }
        }
    };
    s.rasters.insert(0, raster);
    let mut kept = 0;
    s.rasters.retain(|r| {
        let first = kept == 0;
        kept += r.rgba.len();
        first || kept <= CACHE_BYTES
    });
    let r = &s.rasters[0];
    Ok(Picture::Rgba(RgbaPicture {
        size: r.size,
        data: &r.rgba,
        colour: RgbaColour::Rec709Encoded,
        display: intrinsic,
    }))
}

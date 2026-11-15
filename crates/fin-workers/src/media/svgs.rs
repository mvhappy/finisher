//! SVG image layers' rasters for `media.look` (6D Decision 13, Task 14). The manifest's file is
//! opened by the no-follow opener (checked against its recorded size and mtime: a changed file
//! is `ORIGINALS_MISSING {reason: changed}`), **sanitised again** by the one sanitiser
//! (`fin_probe::svg::sanitise`, also run at add: defence in depth), loaded by
//! `fin-graphics::svg` with the project's pinned faces only, and rasterised at the ladder size
//! of its effective scale (`fit` base box × transform scale × `out / timeline`; Decision 3).
//! Rasters are cached by (fingerprint, raster size) in [`State`]; the parsed tree is not
//! (Decision 14: parsing is cheap, the raster is what is kept).
//!
//! **Fonts.** The picture provider's frame context does not yet carry the project's pins or
//! the worker font cache's bytes, so text is loaded against an empty pin set: an SVG's text
//! draws nothing here (never a system or fallback face), and its `FONT_UNPINNED` part skip
//! needs a channel the provider does not have yet. Both are wiring in the shared
//! `pictures.rs`/`look.rs` that Task 14 left out of its scope.

use std::io::Read;
use std::sync::Arc;

use fin_compositor::{LayerIssue, Picture, RgbaColour, RgbaPicture, base_box};
use fin_core::CoreError;
use fin_core::eval::Layer;
use fin_media::Size;
use fin_media::jobs::ManifestAsset;
use fin_text::FontBytes;
use serde_json::json;

use super::open_cache::{missing, open_original_in};
use super::pictures::Ctx;

/// The most raster bytes kept (least recently used out first; the newest always stays).
const CACHE_BYTES: usize = 256 * 1024 * 1024;
/// The largest SVG file read (as the probe's whole-file limit).
const READ_LIMIT: u64 = 256 * 1024 * 1024;
/// Intrinsic sizes kept, by fingerprint.
const SIZES_KEPT: usize = 256;

/// One cached raster.
struct Raster {
    fingerprint: String,
    size: Size,
    rgba: Vec<u8>,
}

/// What this source keeps between frames and jobs: each SVG's intrinsic size by fingerprint
/// (so the raster size is known before any parse) and its rasters, most recently used first.
#[derive(Default)]
pub(crate) struct State {
    intrinsic: Vec<(String, Size)>,
    rasters: Vec<Raster>,
}

/// No font bytes: what the frame context gives until it carries the pinned faces.
struct NoFonts;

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

/// The sanitiser's facts of `bytes` (`SVG_UNSAFE`, `SVG_INVALID`).
fn sanitise(bytes: &[u8]) -> Result<fin_probe::svg::SvgFacts, LayerIssue> {
    let text = std::str::from_utf8(bytes).map_err(|_| LayerIssue {
        code: "SVG_INVALID".into(),
        details: json!({ "reason": "the SVG is not UTF-8" }),
    })?;
    fin_probe::svg::sanitise(text).map_err(issue)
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
    // The intrinsic size: kept, else from this read's sanitiser run.
    let mut read_now = None;
    let intrinsic = match s.intrinsic.iter().find(|(f, _)| f == fp) {
        Some(&(_, size)) => size,
        None => {
            let bytes = read(asset, ctx)?;
            let size = sanitise(&bytes)?.size;
            if s.intrinsic.len() == SIZES_KEPT {
                s.intrinsic.remove(0);
            }
            s.intrinsic.push((fp.to_string(), size));
            read_now = Some(bytes);
            size
        }
    };
    let size = fin_graphics::svg::raster_size(intrinsic, effective_scale(intrinsic, l, ctx));
    let cached = s
        .rasters
        .iter()
        .position(|r| r.fingerprint == fp && r.size == size);
    let raster = match cached {
        Some(i) => s.rasters.remove(i),
        None => {
            let bytes = match read_now {
                Some(b) => b,
                None => {
                    let b = read(asset, ctx)?;
                    sanitise(&b)?;
                    b
                }
            };
            // usvg converts and resvg renders recursively: on the sanitiser's own large stack,
            // never the job thread's (6D Task 14 review B1).
            let rgba = fin_probe::svg::on_convert_stack(|| {
                let tree = fin_graphics::svg::load(&bytes, &NoFonts, &[])?;
                fin_graphics::svg::raster(&tree, size)
            })
            .unwrap_or_else(|| {
                Err(
                    CoreError::new("SVG_INVALID", "the SVG could not be rasterised")
                        .with_details(json!({ "reason": "the SVG could not be rasterised" })),
                )
            })
            .map_err(issue)?;
            Raster {
                fingerprint: fp.to_string(),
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

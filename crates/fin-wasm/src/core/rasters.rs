//! The client's layer rasters (6F Decision 16, Task 10): images and SVGs rasterised in the
//! render worker by the very functions the look's worker calls, so a raster is an input handed
//! to the browser compositor exactly as `fin look` hands it to the native one.
//!
//! - **Images** ([`image`]): `fin_graphics::image::decode` with the default limits, the call of
//!   `fin-workers`' `media/images.rs`, after the same whole-file bound. PNG and WebP rasters are
//!   cross-architecture T0 (scalar integer code); JPEG rasters are per architecture (6D Decision
//!   25: `zune-jpeg`'s SIMD IDCT), informational only.
//! - **SVG** ([`svg`]): drawn only behind a passing `media.svgCheck` verdict of the same bytes
//!   (the client asks `media.svgVerdict`): no verdict, or a verdict of other bytes (BLAKE3), is
//!   `LAYER_UNAVAILABLE {reason: svgUnchecked}`. The bytes are **sanitised again** by the one
//!   pre-pass (`fin_graphics::svg::sanitise`, defence in depth, as the look's worker does), then
//!   converted and drawn as `fin-workers`' `media/svgs.rs` draws them: pinned faces only (none
//!   yet, as there), at the raster ladder size of the layer's effective scale, never larger on
//!   either axis than the raster the check drew. SVG rasters are per architecture (tiny-skia's
//!   SIMD paths, 6D Decision 25).
//! - **Captions** are drawn by the compositor itself, from the render worker's fonts and each
//!   caption's request ([`crate::core::captions`], `fin-captions`' raster and cache, #860); a
//!   caption without a layout is `CAPTIONS_UNMEASURED`-skipped and reported.

use std::sync::Arc;

use fin_core::CoreError;
use fin_graphics::image::{DecodedImage, ImageColour, ImageLimits};
use fin_media::Size;
use fin_text::FontBytes;
use serde_json::{Value, json};

/// The largest SVG drawn (the workers' `READ_LIMIT`, `fin-workers` `media/svgs.rs`).
pub const SVG_READ_LIMIT: usize = 256 * 1024 * 1024;

/// A passing `media.svgVerdict` answer, as the raster needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SvgPass {
    /// The checked bytes' BLAKE3 (hex).
    pub blake3: String,
    /// The raster the check drew: this raster is at most this on each axis.
    pub raster: Size,
}

/// An SVG layer's raster.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SvgRaster {
    /// The raster's size (the ladder step of the layer's scale, clamped to the checked raster).
    pub size: Size,
    /// The SVG's intrinsic size (the picture's display size).
    pub display: Size,
    /// Premultiplied RGBA8, row-major, tight.
    pub rgba: Vec<u8>,
    /// The font families usvg asked for (`svgFonts`).
    pub fonts: Vec<String>,
}

/// No font bytes: the preview converts an SVG with no faces, as its faceless `media.svgCheck`
/// pass did (`media.svgVerdict` answers only that one), so its text draws nothing, never a system
/// or fallback face (a look converts with the project's pinned faces: `fin-workers`
/// `media/svgs.rs`, #275).
struct NoFonts;

impl FontBytes for NoFonts {
    fn get(&self, _: &str) -> Option<Arc<[u8]>> {
        None
    }
}

/// The BLAKE3 (hex) of `bytes`: what a verdict names (the check's `blake3`).
pub fn blake3_hex(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

/// `srgb` or `displayP3`, as the bindings answer an image's colour.
pub fn colour_name(c: ImageColour) -> &'static str {
    match c {
        ImageColour::Srgb => "srgb",
        ImageColour::DisplayP3 => "displayP3",
    }
}

/// An image layer's raster: premultiplied RGBA8, display-oriented, its colour classified, as the
/// look's worker decodes it (a file past the default `max_bytes` is `MEDIA_LIMIT {limit:
/// imagePixels, reason: fileBytes}` there too).
pub fn image(bytes: &[u8]) -> Result<DecodedImage, CoreError> {
    let limits = ImageLimits::default();
    if bytes.len() as u64 > limits.max_bytes {
        return Err(CoreError::new(
            "MEDIA_LIMIT",
            format!(
                "the image file is {} bytes, past {}",
                bytes.len(),
                limits.max_bytes
            ),
        )
        .with_details(
            json!({ "limit": "imagePixels", "reason": "fileBytes", "maxBytes": limits.max_bytes }),
        ));
    }
    fin_graphics::image::decode(bytes, &limits)
}

/// The pass in a `media.svgVerdict` answer (JSON): `None` unless `state` is `pass`.
pub fn verdict_pass(answer: &str) -> Result<Option<SvgPass>, CoreError> {
    let bad = |why: &str| {
        CoreError::new(
            "INVALID_REQUEST",
            format!("the SVG verdict is not a media.svgVerdict answer: {why}"),
        )
        .with_details(json!({ "field": "verdict", "why": why }))
    };
    let v: Value = serde_json::from_str(answer).map_err(|e| bad(&e.to_string()))?;
    if v["state"] != "pass" {
        return Ok(None);
    }
    let blake3 = v["blake3"]
        .as_str()
        .ok_or_else(|| bad("a pass has no blake3"))?;
    let side = |k: &str| {
        v["raster"][k]
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(|| bad("a pass has no raster size"))
    };
    Ok(Some(SvgPass {
        blake3: blake3.to_string(),
        raster: Size::new(side("width")?, side("height")?),
    }))
}

/// `LAYER_UNAVAILABLE {reason: svgUnchecked, why}`, as the look's (retryable: ask again).
fn unchecked(why: &str) -> CoreError {
    CoreError::new(
        "LAYER_UNAVAILABLE",
        "the SVG layer is drawn only behind a passing check of these bytes (media.svgVerdict)",
    )
    .with_details(json!({ "reason": "svgUnchecked", "why": why, "retryable": true }))
}

fn svg_invalid(reason: &str) -> CoreError {
    CoreError::new("SVG_INVALID", format!("the SVG cannot be read: {reason}"))
        .with_details(json!({ "reason": reason }))
}

/// An SVG layer's raster at `scale` (the layer's base box over its intrinsic size × its larger
/// transform scale × the larger `out / timeline` ratio, as the look computes it), behind
/// `verdict`: no verdict or one of other bytes is `svgUnchecked`; then the pre-pass again
/// (`SVG_UNSAFE`, `SVG_INVALID`), and the look's conversion and raster at the ladder size,
/// clamped to the checked raster on each axis.
pub fn svg(bytes: &[u8], verdict: Option<&SvgPass>, scale: f64) -> Result<SvgRaster, CoreError> {
    let pass = verdict.ok_or_else(|| unchecked("noVerdict"))?;
    if bytes.len() > SVG_READ_LIMIT {
        return Err(CoreError::new(
            "MEDIA_LIMIT",
            format!("the SVG is {} bytes, past {SVG_READ_LIMIT}", bytes.len()),
        )
        .with_details(json!({ "limit": "svgBytes", "value": bytes.len() })));
    }
    if blake3_hex(bytes) != pass.blake3 {
        return Err(unchecked("otherBytes"));
    }
    let text = std::str::from_utf8(bytes).map_err(|_| svg_invalid("the SVG is not UTF-8"))?;
    let display = fin_graphics::svg::sanitise(text)?.size;
    let ladder = fin_graphics::svg::raster_size(display, scale);
    let size = Size::new(
        ladder.width.min(pass.raster.width),
        ladder.height.min(pass.raster.height),
    );
    let drawn = fin_graphics::svg::on_convert_stack(|| {
        let c = fin_graphics::svg::convert(bytes, &NoFonts, &[])?;
        let rgba = fin_graphics::svg::raster(&c.tree, size)?;
        Ok::<_, CoreError>((rgba, c.fonts))
    })
    .unwrap_or_else(|| {
        Err(svg_invalid(
            "the SVG could not be converted (usvg or resvg failed)",
        ))
    })?;
    Ok(SvgRaster {
        size,
        display,
        rgba: drawn.0,
        fonts: drawn.1,
    })
}

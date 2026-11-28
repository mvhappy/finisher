//! The compositor binding's argument checks and refusals (Task 8), plain Rust so they are tested
//! natively against their catalogue rows (`tests/compositor_args.rs`): a bad argument is
//! `INVALID_ARGUMENT {field, value?, expected?, actual?}`, a layer whose picture is not set is
//! skipped as `LAYER_UNAVAILABLE {reason: notYet, asset}`, and a call while a render runs is
//! `CONFLICT`. Task 9 adds the checks of the texture and planes imports (`importVideoFrame`,
//! `importBitmap`, `importTexture`, `setFrame`).

use fin_compositor::{LayerIssue, RgbaColour};
use fin_core::CoreError;
use fin_core::eval::{FramePlan, ItemKind, Layer};
use fin_media::{ColourTags, PixelFormat, Size};
use serde::Deserialize;
use serde_json::json;

/// A canvas format as `navigator.gpu.getPreferredCanvasFormat()` names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasFormat {
    Bgra8Unorm,
    Rgba8Unorm,
}

fn invalid(message: String, details: serde_json::Value) -> CoreError {
    CoreError::new("INVALID_ARGUMENT", message).with_details(details)
}

/// `bgra8unorm` or `rgba8unorm`.
pub fn canvas_format(name: &str) -> Result<CanvasFormat, CoreError> {
    match name {
        "bgra8unorm" => Ok(CanvasFormat::Bgra8Unorm),
        "rgba8unorm" => Ok(CanvasFormat::Rgba8Unorm),
        _ => Err(invalid(
            format!("{name:?} is not a canvas format (bgra8unorm or rgba8unorm)"),
            json!({ "field": "canvasFormat", "value": name }),
        )),
    }
}

/// A picture's colour as `rasterImage` names it: `srgb` or `displayP3`.
pub fn picture_colour(name: &str) -> Result<RgbaColour, CoreError> {
    match name {
        "srgb" => Ok(RgbaColour::Rec709Encoded),
        "displayP3" => Ok(RgbaColour::DisplayP3Encoded),
        _ => Err(invalid(
            format!("{name:?} is not a picture colour (srgb or displayP3)"),
            json!({ "field": "colour", "value": name }),
        )),
    }
}

/// A `width × height` premultiplied RGBA8 picture is `width × height × 4` bytes, and neither
/// side is 0.
pub fn picture_size(width: u32, height: u32, len: usize) -> Result<(), CoreError> {
    let expected = u64::from(width) * u64::from(height) * 4;
    let actual = len as u64;
    if width == 0 || height == 0 || actual != expected {
        return Err(invalid(
            format!("a {width}×{height} picture is {expected} bytes and not empty, not {actual}"),
            json!({ "field": "rgba", "expected": expected, "actual": actual }),
        ));
    }
    Ok(())
}

/// The frame plan `renderReadback` draws (the `Session`'s `frameJson`).
pub fn plan(json: &str) -> Result<FramePlan, CoreError> {
    serde_json::from_str(json).map_err(|e| {
        invalid(
            format!("the frame plan does not parse: {e}"),
            json!({ "field": "planJson" }),
        )
    })
}

/// The skip of a layer whose picture `setPicture` has not set (yet).
pub fn missing_picture(asset: &str) -> LayerIssue {
    LayerIssue {
        code: "LAYER_UNAVAILABLE".into(),
        details: json!({ "reason": "notYet", "asset": asset }),
    }
}

/// A call while a render runs.
pub fn busy() -> CoreError {
    CoreError::new("CONFLICT", "the compositor is busy with another render")
}

/// A picture's size, neither side 0 (`field` names the argument: `size`, `display`).
pub fn picture_dims(field: &str, width: u32, height: u32) -> Result<Size, CoreError> {
    if width == 0 || height == 0 {
        return Err(invalid(
            format!("a picture's {field} is at least 1 px a side, not {width}×{height}"),
            json!({ "field": field, "value": format!("{width}x{height}") }),
        ));
    }
    Ok(Size::new(width, height))
}

/// The size the base box is fitted from: `width × height` (a proxy's original display size),
/// or `size` when both are 0.
pub fn display_or(size: Size, width: u32, height: u32) -> Result<Size, CoreError> {
    if width == 0 && height == 0 {
        return Ok(size);
    }
    picture_dims("display", width, height)
}

/// A decoded frame's layout as `VideoFrame.format` names it: `I420` or `NV12` (what the
/// compositor's YUV ingest reads in the browser; 10-bit proxies are not made, Decision 7).
pub fn pixel_format(name: &str) -> Result<PixelFormat, CoreError> {
    match name {
        "I420" => Ok(PixelFormat::I420),
        "NV12" => Ok(PixelFormat::Nv12),
        _ => Err(invalid(
            format!("{name:?} is not a frame layout the compositor reads (I420 or NV12)"),
            json!({ "field": "format", "value": name }),
        )),
    }
}

/// One plane of `VideoFrame.copyTo`'s answer (`PlaneLayout`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct Plane {
    pub offset: usize,
    pub stride: usize,
}

/// The planes `VideoFrame.copyTo` wrote into a buffer of `len` bytes for a `width × height`
/// frame of `format` (`layout_json`: its `PlaneLayout[]`): one per plane of the layout, each
/// stride at least its row and each plane inside the buffer. `INVALID_ARGUMENT {field: layout}`
/// otherwise.
pub fn planes(
    format: PixelFormat,
    size: Size,
    len: usize,
    layout_json: &str,
) -> Result<Vec<Plane>, CoreError> {
    let bad = |why: String| invalid(why, json!({ "field": "layout" }));
    let layout: Vec<Plane> = serde_json::from_str(layout_json)
        .map_err(|e| bad(format!("the plane layout does not parse: {e}")))?;
    let (w, h) = (size.width as usize, size.height as usize);
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    let rows: &[(usize, usize)] = match format {
        PixelFormat::Nv12 => &[(w, h), (2 * cw, ch)],
        _ => &[(w, h), (cw, ch), (cw, ch)],
    };
    if layout.len() != rows.len() {
        return Err(bad(format!(
            "a {format:?} frame has {} planes, the layout {}",
            rows.len(),
            layout.len()
        )));
    }
    for (k, (p, &(row, n))) in layout.iter().zip(rows).enumerate() {
        let end = p
            .stride
            .checked_mul(n)
            .and_then(|b| b.checked_add(p.offset));
        if p.stride < row || end.is_none_or(|e| e > len) {
            return Err(bad(format!(
                "plane {k} (offset {}, stride {}) does not hold {n} rows of {row} bytes in {len}",
                p.offset, p.stride
            )));
        }
    }
    Ok(layout)
}

/// A frame's colour tags as the model writes them (`ColourTags` JSON: the proxy's, which the
/// native ingest reads too).
pub fn colour_tags(json: &str) -> Result<ColourTags, CoreError> {
    serde_json::from_str(json).map_err(|e| {
        invalid(
            format!("the colour tags do not parse: {e}"),
            json!({ "field": "colourTags" }),
        )
    })
}

/// `renderToCanvas` before `attachCanvas`.
pub fn no_canvas() -> CoreError {
    invalid(
        "no canvas is attached (attachCanvas first)".into(),
        json!({ "field": "canvas" }),
    )
}

/// The key a layer's picture is set and looked up under (review B3). Children of a nested
/// timeline keep their own item ids, so a timeline nested twice gives two layers of one item:
/// at two local times they are two pictures, `item@local` (the canonical rational, as the plan's
/// JSON writes it; `src/compositor-provider.ts` `pictureKey` makes the same string); at one time
/// they are one picture. An image's raster is the same at every time: its key is the item.
pub fn picture_key(l: &Layer) -> String {
    if l.kind == ItemKind::Image {
        l.item.clone()
    } else {
        format!("{}@{}", l.item, l.local)
    }
}

/// `importTexture`'s texture, as the `GPUTexture` reports itself, against what the call says
/// (review B4): wgpu takes a wrapped texture's metadata from the descriptor it is given, so a
/// texture of another size would be sampled out of bounds and one of another format or usage
/// would fail the frame. `size` and `rgba8unorm` with `TEXTURE_BINDING` (0x04); a size or usage
/// that differs is `INVALID_ARGUMENT {field: texture, value}`, a format
/// `UNSUPPORTED_PIXEL_FORMAT {format, reason}`.
pub fn page_texture(
    size: Size,
    width: u32,
    height: u32,
    format: &str,
    usage: u32,
) -> Result<(), CoreError> {
    if format != "rgba8unorm" {
        return Err(CoreError::new(
            "UNSUPPORTED_PIXEL_FORMAT",
            format!("a page texture is rgba8unorm, not {format}"),
        )
        .with_details(json!({ "format": format, "reason": "a page texture is rgba8unorm" })));
    }
    if (width, height) != (size.width, size.height) {
        return Err(invalid(
            format!(
                "the texture is {width}×{height}, not the {}×{} said",
                size.width, size.height
            ),
            json!({ "field": "texture", "value": format!("{width}x{height}") }),
        ));
    }
    if usage & 0x04 == 0 {
        return Err(invalid(
            format!("the texture cannot be sampled (usage {usage}, no TEXTURE_BINDING)"),
            json!({ "field": "texture", "value": format!("usage {usage}") }),
        ));
    }
    Ok(())
}

/// A `copyExternalImageToTexture` the browser threw on, or whose validation scope caught an
/// error (the texture left invalid): `INTERNAL {where, error}`, the cause kept.
pub fn external_copy_failed(error: &str) -> CoreError {
    CoreError::new("INTERNAL", format!("copyExternalImageToTexture: {error}"))
        .with_details(json!({ "where": "copyExternalImageToTexture", "error": error }))
}

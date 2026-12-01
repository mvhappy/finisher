//! The raster exports of the main build (Task 10, Decision 16): thin wrappers over
//! [`crate::core::rasters`]. An answer is a plain object with the pixels as a `Uint8Array`
//! (`rgba`, premultiplied RGBA8); a refusal is thrown as the core error's `{code, message,
//! details, fix?}`, so the raster worker tells a refusal from a trap (a `WebAssembly.RuntimeError`).

use fin_core::CoreError;
use js_sys::{JSON, Reflect, Uint8Array};
use serde_json::{Value, json};
use wasm_bindgen::prelude::*;

use crate::core::rasters;

/// `e` as the object a refusal is thrown as.
fn thrown(e: &CoreError) -> JsValue {
    serde_json::to_string(e)
        .ok()
        .and_then(|text| JSON::parse(&text).ok())
        .unwrap_or_else(|| JsValue::from_str(&e.message))
}

/// `meta` as an object, with `rgba` set to a copy of `rgba`.
fn answer(meta: &Value, rgba: &[u8]) -> Result<JsValue, JsValue> {
    let o = JSON::parse(&meta.to_string())?;
    Reflect::set(&o, &JsValue::from_str("rgba"), &Uint8Array::from(rgba))?;
    Ok(o)
}

/// An image layer's raster: `{width, height, colour: "srgb" | "displayP3", orientation,
/// warnings, rgba}` (the look's decode, `fin_graphics::image::decode`).
#[wasm_bindgen(js_name = rasterImage)]
pub fn raster_image(bytes: &[u8]) -> Result<JsValue, JsValue> {
    let img = rasters::image(bytes).map_err(|e| thrown(&e))?;
    let meta = json!({
        "width": img.width,
        "height": img.height,
        "colour": rasters::colour_name(img.colour),
        "orientation": img.orientation_applied,
        "warnings": img.warnings,
    });
    answer(&meta, &img.rgba8_premultiplied)
}

/// An SVG layer's raster at `scale` behind `verdict` (the `media.svgVerdict` answer as JSON;
/// absent or not a pass: `LAYER_UNAVAILABLE {reason: svgUnchecked}`): `{width, height,
/// display: {width, height}, fonts, rgba}`.
#[wasm_bindgen(js_name = rasterSvg)]
pub fn raster_svg(bytes: &[u8], verdict: Option<String>, scale: f64) -> Result<JsValue, JsValue> {
    let pass = match verdict.as_deref() {
        Some(v) => rasters::verdict_pass(v).map_err(|e| thrown(&e))?,
        None => None,
    };
    let r = rasters::svg(bytes, pass.as_ref(), scale).map_err(|e| thrown(&e))?;
    let meta = json!({
        "width": r.size.width,
        "height": r.size.height,
        "display": { "width": r.display.width, "height": r.display.height },
        "fonts": r.fonts,
    });
    answer(&meta, &r.rgba)
}

/// A caption's raster, uncached (#860; the compositor draws the same through its cache):
/// `caption_json` the layer's `CaptionPlan`, `request_json` its `TextRequest` (an entry of
/// `Session.captionRequestsJson`), shaped over `fonts` and drawn at `scale` output px per frame px,
/// scaled words as quads when `quads` (else into the block): `{width, height, origin, rgba,
/// quads: [{word, rect, centre, width, height, rgba}]}`. For the T0 runs and diagnostics.
#[wasm_bindgen(js_name = rasterCaption)]
pub fn raster_caption(
    caption_json: &str,
    request_json: &str,
    fonts: &super::fonts::FetchedFonts,
    scale: f64,
    quads: bool,
) -> Result<JsValue, JsValue> {
    let bad = |what: &str, e: serde_json::Error| {
        thrown(
            &CoreError::new("INVALID_FORMAT", format!("the {what} does not decode: {e}"))
                .with_details(json!({ "what": what, "reason": e.to_string() })),
        )
    };
    use crate::core::caption_limits::{MAX_CAPTION_JSON_BYTES, check_bytes};
    check_bytes("captionJson", caption_json.len(), MAX_CAPTION_JSON_BYTES)
        .map_err(|e| thrown(&e))?;
    check_bytes("requestJson", request_json.len(), MAX_CAPTION_JSON_BYTES)
        .map_err(|e| thrown(&e))?;
    let plan = serde_json::from_str(caption_json).map_err(|e| bad("caption", e))?;
    let request = serde_json::from_str(request_json).map_err(|e| bad("request", e))?;
    let scaled = if quads {
        fin_captions::Scaled::Quads
    } else {
        fin_captions::Scaled::Inline
    };
    let r = crate::core::captions::raster(&plan, &request, &fonts.0, scale, scaled)
        .map_err(|e| thrown(&e))?;
    let meta = json!({ "width": r.size.width, "height": r.size.height, "origin": r.origin });
    let o = answer(&meta, &r.rgba8)?;
    let list = js_sys::Array::new();
    for q in &r.quads {
        let m = json!({
            "word": q.word,
            "rect": q.rect,
            "centre": q.centre,
            "width": q.size.width,
            "height": q.size.height,
        });
        list.push(&answer(&m, &q.rgba8)?);
    }
    Reflect::set(&o, &JsValue::from_str("quads"), &list)?;
    Ok(o)
}

/// The output px per frame px a caption layer is drawn at (`fin_captions::raster_scale`, the
/// compositor's and the look worker's rule): in a frame of `frame_width × frame_height` (the
/// layer's timeline resolution) drawn at `out_width × out_height`, for a layer whose transform
/// scale is `[scale_x, scale_y]`. For the T0 runs and diagnostics.
#[wasm_bindgen(js_name = captionRasterScale)]
pub fn caption_raster_scale(
    frame_width: u32,
    frame_height: u32,
    out_width: u32,
    out_height: u32,
    scale_x: f64,
    scale_y: f64,
) -> f64 {
    let frame = fin_core::Resolution {
        width: frame_width,
        height: frame_height,
    };
    let out = fin_captions::Size {
        width: out_width,
        height: out_height,
    };
    fin_captions::raster_scale(frame, out, [scale_x, scale_y])
}

/// The BLAKE3 (hex) of `bytes`: what an SVG verdict names.
#[wasm_bindgen(js_name = blake3Hex)]
pub fn blake3_hex(bytes: &[u8]) -> String {
    rasters::blake3_hex(bytes)
}

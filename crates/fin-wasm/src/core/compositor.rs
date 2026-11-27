//! The compositor binding's argument checks and refusals (Task 8), plain Rust so they are tested
//! natively against their catalogue rows (`tests/compositor_args.rs`): a bad argument is
//! `INVALID_ARGUMENT {field, value?, expected?, actual?}`, a layer whose picture is not set is
//! skipped as `LAYER_UNAVAILABLE {reason: notYet, asset}`, and a call while a render runs is
//! `CONFLICT`.

use fin_compositor::{LayerIssue, RgbaColour};
use fin_core::CoreError;
use fin_core::eval::FramePlan;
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

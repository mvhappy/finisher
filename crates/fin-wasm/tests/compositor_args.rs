//! The compositor binding's refusals (6F Task 8, `core::compositor`): what `Compositor.open`,
//! `setPicture` and `renderReadback` answer for a bad argument, a missing picture or a busy
//! compositor. Each is a row of the error catalogue whose details its type declares (strict
//! mode, `FIN_STRICT_ERRORS=1`, would refuse any other key) and whose keys the journal keeps
//! (`DETAIL_KEYS`).

#![cfg(feature = "main")]

use fin_compositor::RgbaColour;
use fin_core::CoreError;
use fin_core::events::names::DETAIL_KEYS;
use fin_media::{ColourTags, PixelFormat, Size};
use fin_wasm::core::compositor::{
    CanvasFormat, Plane, busy, canvas_format, colour_tags, display_or, missing_picture, no_canvas,
    picture_colour, picture_dims, picture_size, pixel_format, plan, planes,
};
use serde_json::{Value, json};

/// `e`'s details fit its catalogue row and every key is one the journal keeps.
fn fits_its_row(code: &str, details: &Value) {
    let row = fin_errors::find(code).unwrap_or_else(|| panic!("{code} has a row"));
    (row.check)(details).unwrap_or_else(|why| panic!("{code} {details}: {why}"));
    for key in details.as_object().expect("an object").keys() {
        assert!(
            DETAIL_KEYS.get(key).is_some(),
            "{code}.{key} is not in DETAIL_KEYS"
        );
    }
}

fn refusal(e: &CoreError) {
    fits_its_row(&e.code, &e.details);
}

#[test]
fn canvas_formats() {
    assert_eq!(
        canvas_format("bgra8unorm").unwrap(),
        CanvasFormat::Bgra8Unorm
    );
    assert_eq!(
        canvas_format("rgba8unorm").unwrap(),
        CanvasFormat::Rgba8Unorm
    );
    let e = canvas_format("rgb565").unwrap_err();
    assert_eq!(e.code, "INVALID_ARGUMENT");
    assert_eq!(
        e.details,
        json!({ "field": "canvasFormat", "value": "rgb565" })
    );
    refusal(&e);
}

#[test]
fn picture_colours_and_sizes() {
    assert_eq!(picture_colour("srgb").unwrap(), RgbaColour::Rec709Encoded);
    assert_eq!(
        picture_colour("displayP3").unwrap(),
        RgbaColour::DisplayP3Encoded
    );
    let e = picture_colour("rec2020").unwrap_err();
    assert_eq!(e.details, json!({ "field": "colour", "value": "rec2020" }));
    refusal(&e);
    assert!(picture_size(2, 3, 24).is_ok());
    for (w, h, len, expected) in [(2, 3, 23, 24), (0, 3, 0, 0), (2, 0, 0, 0)] {
        let e = picture_size(w, h, len).unwrap_err();
        assert_eq!(e.code, "INVALID_ARGUMENT");
        assert_eq!(
            e.details,
            json!({ "field": "rgba", "expected": expected, "actual": len })
        );
        refusal(&e);
    }
}

#[test]
fn a_frame_plan_that_does_not_parse() {
    let e = plan("{").unwrap_err();
    assert_eq!(e.code, "INVALID_ARGUMENT");
    assert_eq!(e.details, json!({ "field": "planJson" }));
    refusal(&e);
}

#[test]
fn a_missing_picture_and_a_busy_compositor() {
    let issue = missing_picture("a1");
    assert_eq!(issue.code, "LAYER_UNAVAILABLE");
    assert_eq!(issue.details, json!({ "reason": "notYet", "asset": "a1" }));
    fits_its_row(&issue.code, &issue.details);
    let e = busy();
    assert_eq!(e.code, "CONFLICT");
    refusal(&e);
}

/// Task 9's imports: the frame layouts the planes ingest reads, `VideoFrame.copyTo`'s plane
/// layout checked against the buffer, the colour tags, picture and display sizes, and a canvas
/// render before `attachCanvas`.
#[test]
fn texture_and_planes_imports() {
    assert_eq!(pixel_format("I420").unwrap(), PixelFormat::I420);
    assert_eq!(pixel_format("NV12").unwrap(), PixelFormat::Nv12);
    let e = pixel_format("I420A").unwrap_err();
    assert_eq!(e.details, json!({ "field": "format", "value": "I420A" }));
    refusal(&e);

    // A 5×3 I420 frame: Y 5×3, U and V 3×2, packed tight.
    let size = Size::new(5, 3);
    let tight = r#"[{"offset":0,"stride":5},{"offset":15,"stride":3},{"offset":21,"stride":3}]"#;
    assert_eq!(
        planes(PixelFormat::I420, size, 27, tight).unwrap(),
        vec![
            Plane {
                offset: 0,
                stride: 5
            },
            Plane {
                offset: 15,
                stride: 3
            },
            Plane {
                offset: 21,
                stride: 3
            }
        ]
    );
    let nv12 = r#"[{"offset":0,"stride":6},{"offset":18,"stride":6}]"#;
    assert_eq!(planes(PixelFormat::Nv12, size, 30, nv12).unwrap().len(), 2);
    for (format, len, layout) in [
        (PixelFormat::I420, 26, tight),
        (
            PixelFormat::I420,
            27,
            r#"[{"offset":0,"stride":4},{"offset":15,"stride":3},{"offset":21,"stride":3}]"#,
        ),
        (PixelFormat::I420, 27, nv12),
        (PixelFormat::Nv12, 30, "{"),
        (
            PixelFormat::Nv12,
            30,
            r#"[{"offset":0,"stride":6},{"offset":18446744073709551615,"stride":6}]"#,
        ),
    ] {
        let e = planes(format, size, len, layout).unwrap_err();
        assert_eq!(e.code, "INVALID_ARGUMENT");
        assert_eq!(e.details, json!({ "field": "layout" }), "{layout}");
        refusal(&e);
    }

    let tags = serde_json::to_string(&ColourTags::BT709).unwrap();
    assert_eq!(colour_tags(&tags).unwrap(), ColourTags::BT709);
    let e = colour_tags("{}").unwrap_err();
    assert_eq!(e.details, json!({ "field": "colourTags" }));
    refusal(&e);

    assert_eq!(picture_dims("size", 2, 3).unwrap(), Size::new(2, 3));
    let e = picture_dims("size", 0, 3).unwrap_err();
    assert_eq!(e.details, json!({ "field": "size", "value": "0x3" }));
    refusal(&e);
    assert_eq!(display_or(Size::new(2, 3), 0, 0).unwrap(), Size::new(2, 3));
    assert_eq!(display_or(Size::new(2, 3), 8, 6).unwrap(), Size::new(8, 6));
    let e = display_or(Size::new(2, 3), 8, 0).unwrap_err();
    assert_eq!(e.details, json!({ "field": "display", "value": "8x0" }));
    refusal(&e);

    let e = no_canvas();
    assert_eq!(e.code, "INVALID_ARGUMENT");
    assert_eq!(e.details, json!({ "field": "canvas" }));
    refusal(&e);
}

//! The compositor binding's refusals (6F Task 8, `core::compositor`): what `Compositor.open`,
//! `setPicture` and `renderReadback` answer for a bad argument, a missing picture or a busy
//! compositor. Each is a row of the error catalogue whose details its type declares (strict
//! mode, `FIN_STRICT_ERRORS=1`, would refuse any other key) and whose keys the journal keeps
//! (`DETAIL_KEYS`).

#![cfg(feature = "main")]

use fin_compositor::RgbaColour;
use fin_core::CoreError;
use fin_core::events::names::DETAIL_KEYS;
use fin_wasm::core::compositor::{
    CanvasFormat, busy, canvas_format, missing_picture, picture_colour, picture_size, plan,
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

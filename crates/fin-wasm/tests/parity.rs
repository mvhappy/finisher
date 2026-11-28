//! The parity recording's replay (6F Task 21, `core::parity`, feature `parity`): each answer is
//! given back under its key, the CPU reference over the replay renders what it renders over the
//! provider that was recorded, a key the recording lacks is a miss, and a span outside the blob
//! is refused. The browser runs (`packages/preview/harness/specs/t1.spec.ts`) replay the whole
//! compositor corpus this way.
#![cfg(feature = "parity")]

use std::sync::Arc;

use fin_compositor::{
    LayerIssue, Lut3d, MattePicture, Picture, PictureProvider, RgbaColour, RgbaPicture, reference,
};
use fin_core::eval::{FramePlan, Layer, MaskPlan};
use fin_media::{Range, Size};
use fin_wasm::core::parity::{Replay, key};
use serde_json::json;

fn layer(item: &str, kind: &str, local: &str, asset: &str) -> serde_json::Value {
    json!({ "item": item, "kind": kind, "track": "V1", "local": local, "source": { "asset": asset, "time": local },
        "transform": { "position": [0, 0], "scale": [1, 1], "rotation": 0, "anchor": [0.5, 0.5] },
        "crop": { "left": 0, "right": 0, "top": 0, "bottom": 0 }, "opacity": 1, "blend": "normal" })
}

fn plan(layers: Vec<serde_json::Value>) -> FramePlan {
    serde_json::from_value(json!({ "timeline": "t", "t": "0", "resolution": { "width": 16, "height": 8 }, "layers": layers })).unwrap()
}

/// A provider with one RGBA picture for `img`, an issue for anything else.
struct Direct(Vec<u8>);
impl PictureProvider for Direct {
    fn picture(&mut self, l: &Layer) -> Result<Picture<'_>, LayerIssue> {
        if l.item != "img" {
            return Err(LayerIssue {
                code: "ORIGINALS_MISSING".into(),
                details: json!({ "asset": "b" }),
            });
        }
        Ok(Picture::Rgba(RgbaPicture {
            size: Size::new(4, 2),
            data: &self.0,
            colour: RgbaColour::Rec709Encoded,
            display: Size::new(4, 2),
        }))
    }
    fn matte(&mut self, _: &Layer, _: &MaskPlan) -> Result<Arc<MattePicture>, LayerIssue> {
        unreachable!()
    }
    fn lut(&mut self, _: &str) -> Result<Arc<Lut3d>, LayerIssue> {
        unreachable!()
    }
}

fn texels() -> Vec<u8> {
    (0..32u8)
        .map(|i| if i % 4 == 3 { 255 } else { i * 7 })
        .collect()
}

fn recording(p: &FramePlan) -> (String, Vec<u8>) {
    let blob = texels();
    let (img, other) = (&p.layers[0], &p.layers[1]);
    let table = vec![[0.0f32; 3]; 8];
    let pictures = json!({
        key("picture", img): { "rgba": { "size": { "width": 4, "height": 2 }, "colour": "rec709", "display": { "width": 4, "height": 2 }, "data": [0, 32] } },
        key("picture", other): { "issue": { "code": "ORIGINALS_MISSING", "details": { "asset": "b" } } },
        "lut x": { "lut": { "size": 2, "domain": [[0.0, 0.0, 0.0], [1.0, 1.0, 1.0]], "table": table } },
        "matte m@0 mm@1/2": { "matte": { "size": { "width": 2, "height": 1 }, "range": "full", "luma": [0, 2] } },
    });
    (pictures.to_string(), blob)
}

#[test]
fn replay_renders_what_the_recorded_provider_renders() {
    let p = plan(vec![
        layer("img", "image", "0", "a"),
        layer("c2", "clip", "1/3", "b"),
    ]);
    let (pictures, blob) = recording(&p);
    let mut replay = Replay::new(&pictures, &blob).unwrap();
    let out = Size::new(16, 8);
    let want = reference::render(&p, &mut Direct(texels()), out);
    let got = reference::render(&p, &mut replay, out);
    assert_eq!(got.rgba8, want.rgba8);
    assert_eq!(got.skipped.len(), 1);
    assert_eq!(got.skipped[0].code, "ORIGINALS_MISSING");
    assert_eq!(replay.missed(), &[] as &[String]);
    assert_eq!(replay.lut("x").unwrap().size, 2);
    let m = MaskPlan {
        matte: "mm".into(),
        feather: 0.0,
        choke: 0.0,
        invert: false,
        time: fin_core::Rational::new(1, 2).unwrap(),
    };
    let matte = replay
        .matte(
            &serde_json::from_value(layer("m", "clip", "0", "q")).unwrap(),
            &m,
        )
        .unwrap();
    assert_eq!(
        (matte.luma.as_slice(), matte.range),
        (&[0u8, 7][..], Range::Full)
    );
}

#[test]
fn a_key_not_recorded_is_a_miss() {
    let p = plan(vec![
        layer("img", "image", "0", "a"),
        layer("c2", "clip", "1/3", "b"),
    ]);
    let (pictures, blob) = recording(&p);
    let mut replay = Replay::new(&pictures, &blob).unwrap();
    // Another time of the same item is another key.
    let later = plan(vec![layer("img", "image", "1", "a")]);
    let r = reference::render(&later, &mut replay, Size::new(16, 8));
    assert_eq!(r.skipped[0].code, "LAYER_UNAVAILABLE");
    assert_eq!(replay.missed(), &["picture img@1".to_string()]);
    // A key of the wrong kind is a miss too.
    assert!(replay.lut("nope").is_err());
    assert_eq!(replay.missed().last().map(String::as_str), Some("lut nope"));
    replay.clear_missed();
    assert!(replay.missed().is_empty());
}

#[test]
fn a_span_outside_the_blob_is_refused() {
    let bad = json!({ "picture a@0": { "rgba": { "size": { "width": 4, "height": 2 }, "colour": "rec709", "display": { "width": 4, "height": 2 }, "data": [8, 32] } } });
    let e = Replay::new(&bad.to_string(), &texels()).unwrap_err();
    assert_eq!(e.code, "INVALID_ARGUMENT");
    assert_eq!(e.details["field"], "data");
    let e = Replay::new("{", &[]).unwrap_err();
    assert_eq!(e.details["field"], "pictures");
}

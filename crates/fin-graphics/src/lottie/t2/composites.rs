//! The T2 templates of layers over layers (module docs of [`super`]): mattes, masks, precomps,
//! images, slots and the text slot, built with [`super::templates`]' helpers.

use fin_media::Size;
use serde_json::{Value, json};

use super::templates::{
    at, authored, background, comp, ease, ellipse, fill, gradient, group, ks, layer, path, rect,
    spinning, st, stripes, tr0,
};
use super::{Authored, FR, Feature, OP, picture, text_raster};
use crate::lottie::{SlotValue, TextImage, png_data_url};

use Feature::*;

pub(super) fn mattes() -> Vec<Authored> {
    let cases: [(&'static str, u8, Vec<Feature>); 4] = [
        ("alpha_matte", 1, vec![AlphaMatte]),
        ("alpha_matte_inverted", 2, vec![AlphaMatte, InvertedMatte]),
        ("luma_matte", 3, vec![LumaMatte]),
        ("luma_matte_inverted", 4, vec![LumaMatte, InvertedMatte]),
    ];
    cases
        .into_iter()
        .map(|(name, tt, mut features)| {
            // Alpha mattes: a radial gradient whose opacity falls off; luma: a black-to-white ramp.
            let source = if tt <= 2 {
                vec![ellipse(st(json!([0, 0])), st(json!([300, 300]))), gradient(2, st(json!([0, 0])), st(json!([150, 0])), None)]
            } else {
                let g = json!({ "p": 2, "k": st(json!([0, 0, 0, 0, 1, 1, 1, 1])) });
                vec![rect(st(json!([0, 0])), st(json!([400, 400])), 40.0), json!({ "ty": "gf", "t": 1, "s": st(json!([-200, 0])), "e": st(json!([200, 0])), "g": g, "o": st(json!(100)), "r": 1 })]
            };
            let mut m = layer(1, ks(ease(json!([180, 200, 0]), json!([340, 300, 0])), st(json!([100, 100, 100])), ease(json!([0]), json!([90])), st(json!(100))), source);
            m["td"] = json!(1);
            let mut target = stripes(2, 512.0, 512.0);
            target["tt"] = json!(tt);
            features.push(EasedKeyframes);
            authored(name, features, comp(512, 512, vec![m, target, background(3, 512.0, 512.0)], vec![], json!({})))
        })
        .collect()
}

pub(super) fn masks() -> Vec<Authored> {
    let blob = path(
        true,
        &[
            [120.0, 100.0],
            [400.0, 140.0],
            [380.0, 420.0],
            [90.0, 380.0],
        ],
        60.0,
    );
    let disc = |cx: f64, cy: f64, r: f64| {
        path(
            true,
            &[[cx, cy - r], [cx + r, cy], [cx, cy + r], [cx - r, cy]],
            r * 0.55,
        )
    };
    let mask = |mode: &str, pt: Value, o: Value, inv: bool| json!({ "mode": mode, "pt": pt, "o": o, "inv": inv });
    let moving = ease(
        json!([disc(200.0, 220.0, 110.0)]),
        json!([disc(320.0, 300.0, 150.0)]),
    );
    let cases = [
        (
            "mask_add",
            vec![MaskAdd, EasedKeyframes],
            vec![mask(
                "a",
                st(blob.clone()),
                ease(json!([100]), json!([45])),
                false,
            )],
        ),
        (
            "mask_subtract",
            vec![MaskSubtract, EasedKeyframes],
            vec![
                mask("a", st(blob.clone()), st(json!(100)), false),
                mask("s", moving.clone(), st(json!(100)), false),
            ],
        ),
        (
            "mask_intersect",
            vec![MaskIntersect, MaskAdd, EasedKeyframes],
            vec![
                mask("a", st(blob), st(json!(100)), false),
                mask("i", moving, st(json!(80)), false),
            ],
        ),
    ];
    cases
        .into_iter()
        .map(|(name, features, m)| {
            let mut target = stripes(1, 512.0, 512.0);
            target["hasMask"] = json!(true);
            target["masksProperties"] = json!(m);
            authored(
                name,
                features,
                comp(
                    512,
                    512,
                    vec![target, background(2, 512.0, 512.0)],
                    vec![],
                    json!({}),
                ),
            )
        })
        .collect()
}

pub(super) fn precomps() -> Vec<Authored> {
    let inner = || {
        let mover = ks(
            ease(json!([60, 60, 0]), json!([340, 300, 0])),
            st(json!([100, 100, 100])),
            ease(json!([0]), json!([270])),
            st(json!(100)),
        );
        vec![
            layer(
                1,
                mover,
                vec![
                    rect(st(json!([0, 0])), st(json!([90, 90])), 18.0),
                    fill([0.95, 0.5, 0.1], 100.0),
                ],
            ),
            stripes(2, 400.0, 400.0),
        ]
    };
    let mut remap = json!({ "ty": 0, "ind": 1, "refId": "inner", "w": 400, "h": 400, "ip": 0, "op": OP, "st": 0, "sr": 1, "ks": at(0.0, 0.0) });
    // Time remap: seconds of the precomp shown at each frame, eased and running backwards.
    remap["tm"] = json!({ "a": 1, "k": [
        { "t": 0, "s": [1.8], "o": { "x": [0.6], "y": [0.0] }, "i": { "x": [0.2], "y": [1.0] } },
        { "t": OP - 1, "s": [0.1] },
    ] });
    let mut late = json!({ "ty": 0, "ind": 1, "refId": "middle", "w": 400, "h": 300, "ip": 0, "op": OP, "st": -10, "sr": 1, "ks": spinning(200.0, 150.0) });
    late["ks"]["a"] = st(json!([200, 200, 0]));
    let nested = json!({ "ty": 0, "ind": 1, "refId": "inner", "w": 400, "h": 400, "ip": 0, "op": OP + 20, "st": 0, "sr": 1, "ks": ks(st(json!([200, 200, 0])), st(json!([50, 50, 100])), st(json!(0)), st(json!(80))) });
    vec![
        authored(
            "precomp_time_remap",
            vec![Precomp, TimeRemap, EasedKeyframes],
            comp(
                400,
                400,
                vec![remap],
                vec![json!({ "id": "inner", "layers": inner() })],
                json!({}),
            ),
        ),
        authored(
            "precomp_nested",
            vec![Precomp, EasedKeyframes],
            comp(
                400,
                300,
                vec![late, background(2, 400.0, 300.0)],
                vec![
                    json!({ "id": "inner", "layers": inner() }),
                    json!({ "id": "middle", "layers": [nested, stripes(2, 400.0, 400.0)] }),
                ],
                json!({}),
            ),
        ),
    ]
}

pub(super) fn images() -> Vec<Authored> {
    let pic = |w, h, seed| {
        png_data_url(&picture(Size::new(w, h), seed)).expect("a generated picture encodes")
    };
    let img_ks = || {
        let mut k = ks(
            st(json!([256, 200, 0])),
            ease(json!([100, 100, 100]), json!([260, 200, 100])),
            ease(json!([0]), json!([35])),
            st(json!(85)),
        );
        k["a"] = st(json!([80, 60, 0]));
        k
    };
    let image_layer = json!({ "ty": 2, "ind": 1, "refId": "img", "ip": 0, "op": OP, "st": 0, "sr": 1, "ks": img_ks() });
    let asset = json!({ "id": "img", "w": 160, "h": 120, "e": 1, "u": "", "p": pic(160, 120, 1) });
    let slotted = json!({ "id": "img", "w": 160, "h": 120, "e": 1, "u": "", "p": pic(160, 120, 2), "sid": "photo" });
    let mut slot = authored(
        "image_slot",
        vec![ImageSlot, ImageLayer, EasedKeyframes],
        comp(
            512,
            400,
            vec![image_layer.clone(), background(2, 512.0, 400.0)],
            vec![slotted.clone()],
            json!({ "photo": { "p": slotted } }),
        ),
    );
    slot.values.insert(
        "photo".into(),
        SlotValue::Image(picture(Size::new(96, 200), 5)),
    );
    vec![
        authored(
            "image_layer",
            vec![ImageLayer, EasedKeyframes],
            comp(512, 400, vec![image_layer], vec![asset], json!({})),
        ),
        slot,
    ]
}

pub(super) fn slots() -> Vec<Authored> {
    let colour = json!({ "a": 0, "k": [0.9, 0.2, 0.1], "sid": "fill" });
    let opacity = json!({ "a": 0, "k": 100, "sid": "alpha" });
    let shapes = vec![
        group(
            vec![
                rect(
                    ease(json!([-120, 0]), json!([120, 0])),
                    st(json!([160, 160])),
                    30.0,
                ),
                json!({ "ty": "fl", "c": colour, "o": opacity, "r": 1 }),
            ],
            tr0(),
        ),
        group(
            vec![
                ellipse(st(json!([0, 0])), st(json!([360, 240]))),
                fill([0.2, 0.25, 0.3], 100.0),
            ],
            tr0(),
        ),
    ];
    let mut cn = authored(
        "colour_number_slots",
        vec![ColourSlot, NumberSlot, EasedKeyframes],
        comp(
            512,
            512,
            vec![layer(1, at(256.0, 256.0), shapes)],
            vec![],
            json!({ "fill": { "p": { "a": 0, "k": [0.9, 0.2, 0.1] } }, "alpha": { "p": { "a": 0, "k": 100 } } }),
        ),
    );
    cn.values
        .insert("fill".into(), SlotValue::Colour([0.1, 0.6, 0.9, 1.0]));
    cn.values.insert("alpha".into(), SlotValue::Number(45.0));
    let pos = json!({ "a": 0, "k": [256, 256, 0], "sid": "pos" });
    let size = json!({ "a": 0, "k": [120, 80], "sid": "size" });
    let k = ks(
        pos,
        st(json!([100, 100, 100])),
        ease(json!([0]), json!([120])),
        st(json!(100)),
    );
    let shapes = vec![
        rect(st(json!([0, 0])), size, 12.0),
        fill([0.3, 0.9, 0.5], 100.0),
    ];
    let mut v2 = authored(
        "vec2_slots",
        vec![Vec2Slot, EasedKeyframes],
        comp(
            512,
            512,
            vec![layer(1, k, shapes), background(2, 512.0, 512.0)],
            vec![],
            json!({ "pos": { "p": { "a": 0, "k": [256, 256] } }, "size": { "p": { "a": 0, "k": [120, 80] } } }),
        ),
    );
    v2.values
        .insert("pos".into(), SlotValue::Vec2([330.0, 170.0]));
    v2.values
        .insert("size".into(), SlotValue::Vec2([220.0, 60.0]));
    vec![cn, v2]
}

/// A text slot: a text layer whose document is the slot `title`, drawn as an image (what
/// `fin-captions` gives the look; here a generated text-like raster of the same form).
pub(super) fn text() -> Authored {
    let doc = json!({ "t": "Title", "f": "TestSans-Regular", "s": 40, "fc": [1, 1, 1], "j": 0 });
    let k = ks(
        ease(json!([20, 80, 0]), json!([160, 260, 0])),
        st(json!([100, 100, 100])),
        st(json!(0)),
        st(json!(100)),
    );
    let layer = json!({
        "ty": 5, "ind": 1, "ip": 0, "op": OP, "st": 0, "sr": 1, "ks": k,
        "t": { "d": { "k": [{ "s": doc, "t": 0 }], "sid": "title" }, "p": {}, "m": { "a": st(json!([0, 0])) }, "a": [] },
    });
    let json = json!({
        "v": "5.7.0", "fr": FR, "ip": 0, "op": OP, "w": 400, "h": 400, "assets": [],
        "fonts": { "list": [{ "fName": "TestSans-Regular", "fFamily": "TestSans", "fStyle": "Regular", "ascent": 70 }] },
        "slots": { "title": { "p": { "k": [{ "s": doc, "t": 0 }] } } },
        "layers": [layer, background(2, 400.0, 400.0)],
    });
    let image = |w, bars: &[(f64, f64, f64)]| TextImage {
        image: text_raster(Size::new(w, 96), bars),
        at: [0.0, -40.0],
        scale: 2.0,
    };
    let mut a = authored(
        "text_slot",
        vec![TextSlot, EasedKeyframes],
        json.to_string(),
    );
    a.text = Some((
        "title",
        image(
            240,
            &[
                (20.0, 10.0, 9.0),
                (60.0, -14.0, 7.5),
                (110.0, 22.0, 11.0),
                (170.0, 0.0, 6.0),
            ],
        ),
        image(
            380,
            &[
                (30.0, 30.0, 12.0),
                (95.0, 0.0, 5.0),
                (150.0, -25.0, 8.0),
                (240.0, 12.0, 10.0),
                (330.0, 4.0, 7.0),
            ],
        ),
    ));
    a
}

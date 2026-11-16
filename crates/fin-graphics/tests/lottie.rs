//! Lottie template layers (6D Task 23, Decisions 15–16): the frame of a template time, the
//! plan's colour, number, vec2 and image slots as thorvg slot JSON, text slots drawn by
//! `fin-captions` and injected as image slots, and fonts that must be pinned. Templates are
//! JSON built here; the raster is thorvg's (T1 only: no hash is pinned, Decision 25).
#![cfg(feature = "lottie")]

use std::collections::BTreeMap;
use std::sync::Arc;

use fin_core::eval::PlanValue;
use fin_core::layout::{Measured, TextMeasurer};
use fin_core::{FontFormat, FontPin, FontSource, Fonts, Rational, font_key};
use fin_graphics::lottie::{
    self, PlanSlot, SlotImage, SlotValue, Template, TextImage, frame_index, plan_slot, slots_json,
};
use fin_media::Size;
use fin_text::{FontBytes, Measurer, Shaped};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

fn r(n: i64, d: i64) -> Rational {
    Rational::new(n, d).unwrap()
}

#[test]
fn frame_index_from_template_time() {
    let fr = r(30, 1);
    // Whole frames, and halves rounded to even (0.5 → 0, 1.5 → 2, 2.5 → 2).
    assert_eq!(frame_index(r(0, 1), fr, 0, 90), 0);
    assert_eq!(frame_index(r(1, 30), fr, 0, 90), 1);
    assert_eq!(frame_index(r(1, 60), fr, 0, 90), 0);
    assert_eq!(frame_index(r(3, 60), fr, 0, 90), 2);
    assert_eq!(frame_index(r(5, 60), fr, 0, 90), 2);
    assert_eq!(frame_index(r(7, 60), fr, 0, 90), 4);
    // Just past a half rounds up; just before it, down.
    assert_eq!(frame_index(r(1001, 60_000), fr, 0, 90), 1);
    assert_eq!(frame_index(r(999, 60_000), fr, 0, 90), 0);
    // Clamped to [ip, op − 1], counted from ip.
    assert_eq!(frame_index(r(0, 1), fr, 10, 100), 10);
    assert_eq!(frame_index(r(1, 1), fr, 10, 100), 40);
    assert_eq!(frame_index(r(3, 1), fr, 10, 100), 99);
    assert_eq!(frame_index(r(-1, 1), fr, 10, 100), 10);
    assert_eq!(frame_index(r(i64::MAX, 1), fr, 0, 90), 89);
    assert_eq!(frame_index(r(i64::MIN + 1, 1), fr, 0, 90), 0);
    // NTSC: one frame of 30000/1001 is frame 1.
    assert_eq!(frame_index(r(1001, 30_000), r(30_000, 1001), 0, 90), 1);
    // A template of one frame always draws it.
    assert_eq!(frame_index(r(5, 1), fr, 0, 1), 0);
}

/// Times whose product with the rate does not fit an `i64` rational are still exact: the
/// product is taken in `i128` (each factor below 2⁶³), never read as "past `op`".
#[test]
fn frame_index_of_times_past_i64_products() {
    let ntsc = r(30_000, 1001);
    // A tiny time is frame 0, not the last frame.
    assert_eq!(frame_index(r(1, i64::MAX), ntsc, 0, 90), 0);
    // Just under a second is 29.97… frames: 30.
    assert_eq!(frame_index(r(i64::MAX - 1, i64::MAX), ntsc, 0, 90), 30);
    assert_eq!(frame_index(r(i64::MAX - 1, i64::MAX), ntsc, 10, 100), 40);
    // Its negative clamps to ip.
    assert_eq!(frame_index(r(-(i64::MAX - 1), i64::MAX), ntsc, 10, 100), 10);
    assert_eq!(frame_index(r(i64::MIN + 1, 1), ntsc, 10, 100), 10);
    assert_eq!(frame_index(r(i64::MAX, 1), ntsc, 10, 100), 99);
    // ip near the ends of i64 saturates before the clamp.
    assert_eq!(
        frame_index(r(i64::MAX, 1), ntsc, i64::MAX - 5, i64::MAX),
        i64::MAX - 1
    );
}

/// A 100 × 100 rectangle centred on `(cx, 50)` filled with `colour` at `opacity`; `fill`,
/// `pos` and `layer_pos` are spliced into the fill, the rectangle's position and the layer's
/// (slot ids).
fn square(cx: u32, colour: &str, opacity: &str, fill: &str, pos: &str) -> String {
    square_at(cx, colour, opacity, fill, pos, "")
}

fn square_at(
    cx: u32,
    colour: &str,
    opacity: &str,
    fill: &str,
    pos: &str,
    layer_pos: &str,
) -> String {
    format!(
        r#"{{"ty":4,"ind":1,"ip":0,"op":10,"st":0,"sr":1,
          "ks":{{"o":{{"a":0,"k":100}},"r":{{"a":0,"k":0}},"p":{{"a":0,"k":[{cx},50,0]{layer_pos}}},
                "a":{{"a":0,"k":[0,0,0]}},"s":{{"a":0,"k":[100,100,100]}}}},
          "shapes":[{{"ty":"gr","it":[
            {{"ty":"rc","d":1,"p":{{"a":0,"k":[0,0]{pos}}},"s":{{"a":0,"k":[100,100]}},"r":{{"a":0,"k":0}}}},
            {{"ty":"fl","c":{{"a":0,"k":{colour}{fill}}},"o":{opacity},"r":1}},
            {{"ty":"tr","p":{{"a":0,"k":[0,0]}},"a":{{"a":0,"k":[0,0]}},"s":{{"a":0,"k":[100,100]}},
              "r":{{"a":0,"k":0}},"o":{{"a":0,"k":100}}}}]}}]}}"#
    )
}

/// A 300 × 100, 30 fps, 10-frame template of `layers`, with `extra` top-level keys.
fn comp(layers: &[String], extra: &str) -> Vec<u8> {
    format!(
        r#"{{"v":"5.7.0","fr":30,"ip":0,"op":10,"w":300,"h":100,"nm":"t","ddd":0,"assets":[],{extra}"layers":[{}]}}"#,
        layers.join(",")
    )
    .into_bytes()
}

fn px(rgba: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * w + x) * 4) as usize;
    rgba[i..i + 4].try_into().unwrap()
}

fn load(json: &[u8]) -> (Template, Vec<String>) {
    let p = lottie::prepare(json).unwrap();
    let t = Template::load(p.json.as_deref().unwrap_or(json)).unwrap();
    (t, p.slots)
}

fn values(v: &[(&str, PlanValue)]) -> BTreeMap<String, SlotValue> {
    v.iter()
        .map(|(id, v)| match plan_slot(v) {
            PlanSlot::Value(s) => (id.to_string(), s),
            other => panic!("{other:?}"),
        })
        .collect()
}

#[test]
fn colour_slot_from_plan() {
    let fill = r#","sid":"fill""#;
    let slots = r#""slots":{"fill":{"p":{"a":0,"k":[1,0,0]}}},"#;
    let json = comp(
        &[square(150, "[1,0,0,1]", r#"{"a":0,"k":100}"#, fill, "")],
        slots,
    );
    let (mut t, known) = load(&json);
    assert_eq!(known, vec!["fill".to_string()]);
    let size = Size::new(30, 10);
    assert_eq!(px(&t.render(0, size).unwrap(), 30, 15, 5), [255, 0, 0, 255]);
    // The plan's colour (its alpha is not a Lottie colour's: dropped).
    let v = values(&[("fill", PlanValue::Color([0.0, 1.0, 0.0, 0.5]))]);
    let doc = slots_json(&v, &known).unwrap().unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&doc).unwrap(),
        json!({ "fill": { "p": { "a": 0, "k": [0.0, 1.0, 0.0] } } })
    );
    t.set_slots(&doc).unwrap();
    assert_eq!(px(&t.render(0, size).unwrap(), 30, 15, 5), [0, 255, 0, 255]);
    // Out-of-range and non-finite channels are clamped; ids the template lacks are left out.
    let v = values(&[
        ("fill", PlanValue::Color([2.0, f64::NAN, -1.0, 1.0])),
        ("other", PlanValue::Color([0.0, 0.0, 1.0, 1.0])),
    ]);
    let doc = slots_json(&v, &known).unwrap().unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&doc).unwrap(),
        json!({ "fill": { "p": { "a": 0, "k": [1.0, 0.0, 0.0] } } })
    );
    let only_other = values(&[("other", PlanValue::Color([0.0, 0.0, 1.0, 1.0]))]);
    assert_eq!(slots_json(&only_other, &known).unwrap(), None);
    // A bool is no Lottie slot; text and assets need the worker.
    assert_eq!(plan_slot(&PlanValue::Bool(true)), PlanSlot::Ignored);
    assert_eq!(
        plan_slot(&PlanValue::Text("Hi".into())),
        PlanSlot::Text("Hi".into())
    );
    assert_eq!(
        plan_slot(&PlanValue::Asset { asset: "a1".into() }),
        PlanSlot::Asset("a1".into())
    );
}

#[test]
fn number_and_vec_slots() {
    let opacity = r#"{"a":0,"k":100,"sid":"alpha"}"#;
    let pos = r#","sid":"pos""#;
    let slots = r#""slots":{"alpha":{"p":{"a":0,"k":100}},"pos":{"p":{"a":0,"k":[0,0]}}},"#;
    let json = comp(&[square(150, "[1,0,0,1]", opacity, "", pos)], slots);
    let (mut t, known) = load(&json);
    let size = Size::new(30, 10);
    let before = t.render(0, size).unwrap();
    assert_eq!(px(&before, 30, 15, 5), [255, 0, 0, 255]);
    assert_eq!(px(&before, 30, 5, 5), [0, 0, 0, 0]);
    let v = values(&[
        ("alpha", PlanValue::Number(50.0)),
        ("pos", PlanValue::Vec2([-100.0, 0.0])),
    ]);
    t.set_slots(&slots_json(&v, &known).unwrap().unwrap())
        .unwrap();
    let after = t.render(0, size).unwrap();
    // Moved to the left third, at half opacity (thorvg takes 50 % of 255 as 127).
    assert_eq!(px(&after, 30, 5, 5), [127, 0, 0, 127]);
    assert_eq!(px(&after, 30, 15, 5), [0, 0, 0, 0]);
}

/// A slot on a layer's transform is drawn whether it is set before the template's first render
/// or after one, on the same frame too (the shim steps thorvg off a frame it is on).
#[test]
fn layer_transform_slots() {
    let size = Size::new(30, 10);
    let slots = r#""slots":{"alpha":{"p":{"a":0,"k":100}},"lpos":{"p":{"a":0,"k":[150,50,0]}}},"#;
    let layer = square_at(
        150,
        "[1,0,0,1]",
        r#"{"a":0,"k":100,"sid":"alpha"}"#,
        "",
        "",
        r#","sid":"lpos""#,
    );
    let json = comp(&[layer], slots);
    let v = values(&[
        ("alpha", PlanValue::Number(50.0)),
        ("lpos", PlanValue::Vec2([50.0, 50.0])),
    ]);
    let doc = slots_json(&v, &["alpha".into(), "lpos".into()])
        .unwrap()
        .unwrap();
    // Before the first render: moved and faded.
    let (mut t, _) = load(&json);
    t.set_slots(&doc).unwrap();
    let out = t.render(0, size).unwrap();
    assert_eq!(px(&out, 30, 5, 5), [127, 0, 0, 127]);
    assert_eq!(px(&out, 30, 15, 5), [0, 0, 0, 0]);
    // After one, the same frame again.
    let (mut t, _) = load(&json);
    t.render(0, size).unwrap();
    t.set_slots(&doc).unwrap();
    assert_eq!(t.render(0, size).unwrap(), out);
}

/// A solid `rgba` (straight) picture, premultiplied.
fn solid(size: Size, rgba: [u8; 4]) -> SlotImage {
    let mut px = rgba;
    fin_graphics::image::premultiply(&mut px);
    SlotImage {
        size,
        rgba8: px.repeat((size.width * size.height) as usize),
    }
}

#[test]
fn image_slot_from_asset() {
    let red = lottie::png_data_url(&solid(Size::new(20, 10), [255, 0, 0, 255])).unwrap();
    let asset = json!({ "id": "img", "w": 20, "h": 10, "e": 1, "u": "", "p": red, "sid": "photo" });
    let layer = r#"{"ty":2,"ind":1,"refId":"img","ip":0,"op":10,"st":0,"sr":1,
        "ks":{"o":{"a":0,"k":100},"r":{"a":0,"k":0},"p":{"a":0,"k":[150,50,0]},
              "a":{"a":0,"k":[10,5,0]},"s":{"a":0,"k":[100,100,100]}}}"#;
    let json = format!(
        r#"{{"v":"5.7.0","fr":30,"ip":0,"op":10,"w":300,"h":100,"assets":[{asset}],
            "slots":{{"photo":{{"p":{asset}}}}},"layers":[{layer}]}}"#
    );
    let p = lottie::prepare(json.as_bytes()).unwrap();
    assert_eq!(p.image_slots, vec!["photo".to_string()]);
    // The default image slot is spliced out (thorvg 1.1.3 crashes applying one at load).
    let body: Value = serde_json::from_slice(p.json.as_deref().unwrap()).unwrap();
    assert_eq!(body["slots"], json!({}));
    assert_eq!(body["assets"][0]["sid"], "photo");
    let (mut t, known) = load(json.as_bytes());
    assert_eq!(known, vec!["photo".to_string()]);
    let size = Size::new(300, 100);
    assert_eq!(
        px(&t.render(0, size).unwrap(), 300, 150, 50),
        [255, 0, 0, 255]
    );
    // The asset's pixels, decoded by Finisher (a PNG written by the test writer): an image slot
    // of the same size, half-transparent blue on the right half.
    let mut rgba = Vec::new();
    for _ in 0..10 {
        for x in 0..20 {
            rgba.extend(if x < 10 {
                [0, 0, 255, 255]
            } else {
                [0, 0, 255, 128]
            });
        }
    }
    let png = fin_graphics::image::testing::png(20, 10, &rgba, &Default::default());
    let decoded = fin_graphics::image::decode(&png, &Default::default()).unwrap();
    let img = SlotImage {
        size: Size::new(decoded.width, decoded.height),
        rgba8: decoded.rgba8_premultiplied,
    };
    let v = BTreeMap::from([("photo".to_string(), SlotValue::Image(img))]);
    t.set_slots(&slots_json(&v, &known).unwrap().unwrap())
        .unwrap();
    let out = t.render(0, size).unwrap();
    assert_eq!(px(&out, 300, 145, 50), [0, 0, 255, 255]);
    let half = px(&out, 300, 155, 50);
    assert!(
        half[2].abs_diff(128) <= 1 && half[3].abs_diff(128) <= 1 && half[0] == 0,
        "{half:?}"
    );
    assert_eq!(px(&out, 300, 100, 50), [0, 0, 0, 0]);
}

/// Every slot default thorvg would read as an image asset (any default whose `p.p` is a string,
/// whatever its `w` and `h` say, audio included: thorvg casts what it parses to an image) is
/// spliced out, with or without text slots; an asset's `sid` is an image slot with or without
/// a default.
#[test]
fn every_default_image_slot_is_stripped() {
    let red = lottie::png_data_url(&solid(Size::new(20, 10), [255, 0, 0, 255])).unwrap();
    let defaults = [
        json!({ "id": "d", "e": 1, "u": "", "p": red }),
        json!({ "id": "d", "w": 20, "e": 1, "u": "", "p": red }),
        json!({ "id": "d", "w": "20", "h": null, "e": 1, "u": "", "p": red }),
        json!({ "id": "d", "w": 20, "h": 0, "e": 0, "u": "/nowhere/", "p": "x.png" }),
        json!({ "id": "d", "e": 1, "u": "", "p": "data:audio/mpeg;base64,AAAA" }),
        json!({ "id": "d", "e": 0, "u": "/nowhere/", "p": "x.mp3" }),
    ];
    let asset = json!({ "id": "img", "w": 20, "h": 10, "e": 1, "u": "", "p": red, "sid": "photo" });
    let other = json!({ "id": "img2", "w": 20, "h": 10, "e": 1, "u": "", "p": red, "sid": "bare" });
    let layer = json!({ "ty": 2, "ind": 1, "refId": "img", "ip": 0, "op": 10, "st": 0, "sr": 1,
        "ks": { "o": { "a": 0, "k": 100 }, "r": { "a": 0, "k": 0 }, "p": { "a": 0, "k": [150, 50, 0] },
                "a": { "a": 0, "k": [10, 5, 0] }, "s": { "a": 0, "k": [100, 100, 100] } } });
    let text = json!({ "p": { "k": [{ "s": { "t": "Hi", "f": "F", "s": 40 }, "t": 0 }] } });
    for (i, d) in defaults.iter().enumerate() {
        for with_text in [false, true] {
            let mut slots =
                json!({ "photo": { "p": d }, "fill": { "p": { "a": 0, "k": [1, 0, 0] } } });
            if with_text {
                slots["title"] = text.clone();
            }
            let json = json!({ "v": "5.7.0", "fr": 30, "ip": 0, "op": 10, "w": 300, "h": 100,
                "assets": [asset, other], "slots": slots, "layers": [layer] })
            .to_string();
            let case = format!("default {i}, text slot {with_text}");
            let p = lottie::prepare(json.as_bytes()).unwrap();
            let mut images = p.image_slots.clone();
            images.sort();
            assert_eq!(images, ["bare", "photo"], "{case}");
            for id in ["bare", "photo", "fill"] {
                assert!(
                    p.slots.iter().any(|s| s == id),
                    "{case}: {id} in {:?}",
                    p.slots
                );
            }
            let body = p.instantiate(json.as_bytes(), &[]).unwrap();
            let v: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(
                v["slots"],
                json!({ "fill": { "p": { "a": 0, "k": [1, 0, 0] } } }),
                "{case}"
            );
            let mut t = Template::load(&body).unwrap();
            let out = t.render(0, Size::new(300, 100)).unwrap();
            assert_eq!(px(&out, 300, 150, 50), [255, 0, 0, 255], "{case}");
        }
    }
}

/// A template loaded on one thread renders on another (the worker's family is `Send`).
#[test]
fn a_template_moves_between_threads() {
    let json = comp(
        &[square(150, "[1,0,0,1]", r#"{"a":0,"k":100}"#, "", "")],
        "",
    );
    let (mut t, _) = std::thread::spawn(move || load(&json)).join().unwrap();
    let size = Size::new(30, 10);
    let here = t.render(0, size).unwrap();
    let (there, t) = std::thread::spawn(move || {
        let mut t = t;
        let out = t.render(0, size).unwrap();
        (out, t)
    })
    .join()
    .unwrap();
    assert_eq!(here, there);
    assert_eq!(px(&there, 30, 15, 5), [255, 0, 0, 255]);
    std::thread::spawn(move || drop(t)).join().unwrap();
}

/// Test fonts held in memory by SHA-256.
#[derive(Default)]
struct MapBytes(BTreeMap<String, Arc<[u8]>>);

impl FontBytes for MapBytes {
    fn get(&self, sha256: &str) -> Option<Arc<[u8]>> {
        self.0.get(sha256).cloned()
    }
}

/// `fin-testfonts`' sans, pinned: its bytes and the project's pins.
fn pinned_sans() -> (Arc<MapBytes>, Fonts, String) {
    let data = fin_testfonts::test_sans();
    let sha: String = Sha256::digest(&data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let info = fin_text::font_info(&data).unwrap().remove(0);
    let pin = FontPin {
        family: info.family.clone(),
        weight: info.weight,
        italic: info.italic,
        face: 0,
        sha256: sha.clone(),
        size: data.len() as u64,
        format: FontFormat::Ttf,
        scripts: info.scripts.clone(),
        source: FontSource::Asset { asset: "a9".into() },
    };
    let mut fonts = Fonts::default();
    fonts
        .pins
        .insert(font_key(&info.family, info.weight, info.italic), pin);
    let mut bytes = MapBytes::default();
    bytes.0.insert(sha, data.into());
    (Arc::new(bytes), fonts, info.family)
}

/// A template with one text layer whose document is the text slot `title` (point text, its
/// baseline at (20, 60), left-justified), in `family` (`TestSans-Regular`).
fn text_template(family: &str) -> Vec<u8> {
    let doc = json!({ "t": "Hi", "f": "TestSans-Regular", "s": 40, "fc": [1, 1, 1], "j": 0 });
    let layer = json!({
        "ty": 5, "ind": 1, "ip": 0, "op": 10, "st": 0, "sr": 1,
        "ks": { "o": { "a": 0, "k": 100 }, "r": { "a": 0, "k": 0 },
                "p": { "a": 0, "k": [20, 60, 0] }, "a": { "a": 0, "k": [0, 0, 0] },
                "s": { "a": 0, "k": [100, 100, 100] } },
        "t": { "d": { "k": [{ "s": doc, "t": 0 }], "sid": "title" }, "p": {}, "m": { "a": { "a": 0, "k": [0, 0] } }, "a": [] },
    });
    json!({
        "v": "5.7.0", "fr": 30, "ip": 0, "op": 10, "w": 300, "h": 100, "assets": [],
        "fonts": { "list": [{ "fName": "TestSans-Regular", "fFamily": family, "fStyle": "Regular", "ascent": 70 }] },
        "slots": { "title": { "p": { "k": [{ "s": doc, "t": 0 }] } } },
        "layers": [layer],
    })
    .to_string()
    .into_bytes()
}

fn base64_decode(s: &str) -> Vec<u8> {
    let abc = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::new();
    let (mut acc, mut bits) = (0u32, 0);
    for c in s.bytes().filter(|&c| c != b'=') {
        acc = acc << 6 | abc.iter().position(|&a| a == c).unwrap() as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    out
}

/// The premultiplied pixels of a PNG data URL.
fn data_url_pixels(url: &str) -> (Size, Vec<u8>) {
    let png = base64_decode(url.strip_prefix("data:image/png;base64,").unwrap());
    let d = png::Decoder::new(std::io::Cursor::new(png));
    let mut r = d.read_info().unwrap();
    let mut buf = vec![0; r.output_buffer_size().unwrap()];
    let info = r.next_frame(&mut buf).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgba);
    buf.truncate(info.buffer_size());
    fin_graphics::image::premultiply(&mut buf);
    (Size::new(info.width, info.height), buf)
}

#[test]
fn text_slot_rasterised_by_fin_captions() {
    let (bytes, pins, family) = pinned_sans();
    let json = text_template(&family);
    let p = lottie::prepare(&json).unwrap();
    assert_eq!(p.texts.len(), 1);
    let slot = &p.texts[0];
    assert_eq!(slot.id, "title");
    assert_eq!(slot.doc.size, 40.0);
    assert!(!p.slots.contains(&"title".to_string()));
    let size = Size::new(300, 100);
    // thorvg never draws the text itself: without a raster, nothing is drawn.
    let mut t = Template::load(&p.instantiate(&json, &[]).unwrap()).unwrap();
    assert!(t.render(0, size).unwrap().iter().all(|&b| b == 0));

    // The plan's text, laid out by fin-text and drawn by fin-captions at 2× (oversampled).
    let words = lottie::TextDoc::words("Hello there");
    let req = lottie::text_request(&slot.doc, words.clone(), &p.fonts, &pins).unwrap();
    let m = Measurer::new(bytes.clone());
    let Measured::Layout(layout) = m.measure(&req).unwrap() else {
        panic!("the font is present")
    };
    let Shaped::Text(shaped) = m.shape(&req).unwrap() else {
        panic!("the font is present")
    };
    let plan = lottie::caption_plan(&slot.doc, &words, layout.clone());
    let scale = 2.0;
    let raster = fin_captions::raster(&plan, &shaped, &*bytes, scale).unwrap();
    assert!(
        raster.rgba8.iter().any(|&b| b != 0),
        "the caption raster draws"
    );
    let origin = lottie::layout_origin(&slot.doc, &layout);
    let at = [origin[0] + raster.origin[0], origin[1] + raster.origin[1]];
    let image = SlotImage {
        size: Size::new(raster.size.width, raster.size.height),
        rgba8: raster.rgba8.clone(),
    };
    let ti = TextImage {
        image: image.clone(),
        at,
        scale,
    };
    let body = p.instantiate(&json, &[("title", &ti)]).unwrap();
    // The injected image's pixels are fin-captions' raster, byte for byte.
    let v: Value = serde_json::from_slice(&body).unwrap();
    let asset = v["assets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == lottie::image_sid("title"))
        .unwrap();
    assert_eq!(asset["w"], raster.size.width);
    assert_eq!(asset["h"], raster.size.height);
    let (got_size, got) = data_url_pixels(asset["p"].as_str().unwrap());
    assert_eq!(got_size, image.size);
    assert_eq!(got, raster.rgba8, "the injected PNG is the caption raster");
    let layers = v["layers"].as_array().unwrap();
    assert_eq!(layers[0]["ty"], 3, "the text layer is a null");
    assert!(layers[0].get("t").is_none());
    assert_eq!(layers[1]["refId"], lottie::image_sid("title"));
    assert_eq!(layers[1]["parent"], 1);
    assert_eq!(layers[1]["ks"]["s"]["k"], json!([50.0, 50.0, 100.0]));
    assert_eq!(layers[1]["ks"]["p"]["k"], json!([at[0], at[1], 0.0]));

    // Drawn where the layout is: the text layer at (20, 60), the raster's box at `at` from it.
    let mut t = Template::load(&body).unwrap();
    let out = t.render(0, size).unwrap();
    let (x0, y0) = (20.0 + at[0], 60.0 + at[1]);
    let (x1, y1) = (
        x0 + f64::from(raster.size.width) / scale,
        y0 + f64::from(raster.size.height) / scale,
    );
    let (mut inside, mut outside) = (0u64, 0u64);
    for y in 0..100 {
        for x in 0..300 {
            let a = u64::from(px(&out, 300, x, y)[3]);
            let (fx, fy) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
            let near = fx > x0 - 2.0 && fx < x1 + 2.0 && fy > y0 - 2.0 && fy < y1 + 2.0;
            if near { inside += a } else { outside += a }
        }
    }
    assert!(inside > 0, "the text is drawn");
    assert_eq!(outside, 0, "nothing is drawn outside the text's box");
}

#[test]
fn unpinned_template_font_skipped() {
    let (_, pins, family) = pinned_sans();
    let json = text_template("Missing Sans");
    let p = lottie::prepare(&json).unwrap();
    assert_eq!(p.fonts[0].family, "Missing Sans");
    let e = lottie::check_fonts(&p.fonts, &pins).unwrap_err();
    assert_eq!(e.code, "FONT_UNPINNED");
    assert_eq!(e.details["families"], json!(["Missing Sans"]));
    // Laying the slot out refuses the same way: never another face.
    let words = lottie::TextDoc::words("Hello");
    let e = lottie::text_request(&p.texts[0].doc, words, &p.fonts, &pins).unwrap_err();
    assert_eq!(e.code, "FONT_UNPINNED");
    // A template naming only pinned families passes.
    let ok = lottie::prepare(&text_template(&family)).unwrap();
    lottie::check_fonts(&ok.fonts, &pins).unwrap();
}

#[test]
fn malformed_templates_typed() {
    for bad in [&b"{oops"[..], b"[]", b"", b"{\"v\":\"5.7.0\"}"] {
        let e = lottie::prepare(bad)
            .and_then(|p| Template::load(p.json.as_deref().unwrap_or(bad)).map(|_| ()))
            .unwrap_err();
        assert_eq!(
            e.code,
            "TEMPLATE_INVALID",
            "{:?}",
            String::from_utf8_lossy(bad)
        );
        assert_eq!(e.details["reason"], "loadFailed");
    }
    let json = comp(
        &[square(150, "[1,0,0,1]", r#"{"a":0,"k":100}"#, "", "")],
        "",
    );
    let (mut t, _) = load(&json);
    assert_eq!(t.info().count(), 10);
    for size in [Size::new(0, 10), Size::new(lottie::MAX_SIDE + 1, 1)] {
        assert_eq!(t.render(0, size).unwrap_err().code, "INVALID_RANGE");
    }
    let e = t.render(10, Size::new(3, 1)).unwrap_err();
    assert_eq!(e.code, "TEMPLATE_INVALID");
    assert_eq!(e.details["reason"], "renderFailed");
    let e = t.set_slots("{oops").unwrap_err();
    assert_eq!(e.details["reason"], "slots");
}

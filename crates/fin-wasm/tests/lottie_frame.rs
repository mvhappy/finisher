//! The browser's Lottie frame, slots and texts (6F Task 17, Decision 19): `fin-wasm` computes
//! what dotlottie-web draws (the frame, the raster size, the template it loads with its text
//! slots drawn by `fin-captions`, and the slot document it applies) with the code the look's
//! worker runs (`fin-graphics`' pure `lottie-plan`, `fin_media::graphic_time`).
#![cfg(feature = "main")]

use std::collections::BTreeMap;
use std::sync::Arc;

use fin_core::eval::GraphicPlan;
use fin_core::layout::{Measured, TextMeasurer};
use fin_core::{CoreError, FontFormat, FontPin, FontSource, Fonts, Rational, font_key};
use fin_graphics::lottie;
use fin_graphics::lottie::frame;
use fin_media::Size;
use fin_wasm::core::fonts::FetchedFonts;
use fin_wasm::core::lottie_frame::{self, LottieTemplate};
use serde_json::{Value, json};

/// A small deterministic generator (no `rand` in the tree).
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 11
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// The frame by another method than `graphic_time`'s: among the integers next to the float
/// estimate, the one nearest `t × r` by exact `i128` comparison, ties to even, then clamped.
fn oracle(t: Rational, r: Rational, ip: i64, op: i64) -> i64 {
    let (num, den) = (
        i128::from(t.num()) * i128::from(r.num()),
        i128::from(t.den()) * i128::from(r.den()),
    );
    let (num, den) = if den < 0 { (-num, -den) } else { (num, den) };
    let guess = (num as f64 / den as f64).round() as i128;
    // |num/den − n| as the numerator over `den` (×2 to keep halves exact).
    let dist = |n: i128| (2 * num - 2 * n * den).abs();
    let best = (guess - 2..=guess + 2)
        .min_by(|&a, &b| dist(a).cmp(&dist(b)).then((a & 1).cmp(&(b & 1))))
        .expect("five candidates");
    let last = op.saturating_sub(1).max(ip);
    (i128::from(ip) + best).clamp(i128::from(ip), i128::from(last)) as i64
}

#[test]
fn lottie_frame_rule_one_definition() {
    let rates = [
        Rational::from_int(30),
        Rational::from_int(24),
        Rational::from_int(60),
        Rational::new(30_000, 1001).unwrap(),
        Rational::new(24_000, 1001).unwrap(),
        Rational::new(25_123, 1000).unwrap(),
    ];
    let mut g = Lcg(0x6f17);
    let (mut ties, mut low, mut high) = (0, 0, 0);
    for i in 0..1000 {
        let rate = rates[i % rates.len()];
        let total = 1 + g.below(300) as u32;
        let op = i64::from(total);
        // Every fourth time is an exact tie (k + ½ frames); the rest are random rationals,
        // some before the start and some past the end.
        let time = if i % 4 == 0 {
            let k = g.below(u64::from(total) + 4) as i64 - 2;
            // (2k + 1) / (2 × rate) seconds is k + ½ frames.
            Rational::new((2 * k + 1) * rate.den(), 2 * rate.num()).unwrap()
        } else {
            let den = 1 + g.below(100_000) as i64;
            let span = (op + 20) * den / 10;
            Rational::new(g.below(span as u64 * 2) as i64 - span / 4, den).unwrap()
        };
        let wasm = lottie_frame::frame(time, rate, total as f32);
        // The look's worker: `lottie::frame_index(g.time, rate, 0, info.count())`.
        let native = lottie::frame_index(
            time,
            rate,
            0,
            i64::from(lottie::plan::frame_count(total as f32)),
        );
        assert_eq!(
            i64::from(wasm),
            native,
            "time {time:?} rate {rate:?} total {total}"
        );
        assert_eq!(
            native,
            oracle(time, rate, 0, op),
            "time {time:?} rate {rate:?} total {total}"
        );
        let exact = time.num() as f64 * rate.num() as f64 / (time.den() as f64 * rate.den() as f64);
        ties += usize::from(i % 4 == 0 && (0.0..op as f64 - 1.0).contains(&exact));
        low += usize::from(exact < 0.0);
        high += usize::from(exact > op as f64 - 1.0);
    }
    // The run did reach ties inside the template and both clamps.
    assert!(
        ties > 100 && low > 20 && high > 20,
        "ties {ties}, below {low}, past {high}"
    );
    // A tie goes to the even frame (½ → 0, 1½ → 2, 2½ → 2) on both sides.
    let r = Rational::from_int(30);
    for (n, want) in [(1, 0), (3, 2), (5, 2), (7, 4)] {
        let t = Rational::new(n, 60).unwrap();
        assert_eq!(lottie_frame::frame(t, r, 90.0), want);
    }
    // A fractional count: thorvg's 89.5 frames give 90 to draw from.
    assert_eq!(lottie_frame::frame(Rational::from_int(10), r, 89.5), 89);
    // The template rate is the probe's.
    for fr in [30.0, 29.97, 23.976, 59.94, 25.123, 12.5, 0.0, -1.0, 1000.5] {
        assert_eq!(
            lottie_frame::rate(fr),
            fin_probe::lottie::rate(fr),
            "fr {fr}"
        );
    }
}

// ---- Templates (generated here, MIT; no downloaded template) ----

/// A dotLottie file of `animation` (dotLottie 1, deflated), as the asset's file is served.
fn dotlottie(animation: &Value) -> Vec<u8> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.lottie");
    fin_probe::fixtures::write_dotlottie(&path, animation, true);
    std::fs::read(path).unwrap()
}

/// A still PNG of `w` × `h` px of one straight colour, for an image slot.
fn png(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
    let px: Vec<u8> = (0..w * h).flat_map(|_| rgba).collect();
    fin_graphics::image::testing::png(w, h, &px, &Default::default())
}

fn png_url(w: u32, h: u32, rgba: [u8; 4]) -> String {
    format!("data:image/png;base64,{}", base64(&png(w, h, rgba)))
}

/// A template with every slot kind 6D applies: a fill colour (`accent`) and opacity (`fade`),
/// a rectangle's position (`pos`), an image asset (`logo`, its default left out by `prepare`),
/// and a declared slot nothing binds (`unused`).
fn slots_template() -> Value {
    let ks = json!({ "o": { "a": 0, "k": 100 }, "r": { "a": 0, "k": 0 }, "p": { "a": 0, "k": [0, 0, 0] },
                     "a": { "a": 0, "k": [0, 0, 0] }, "s": { "a": 0, "k": [100, 100, 100] } });
    json!({
        "v": "5.7.0", "fr": 30, "ip": 0, "op": 45, "w": 160, "h": 90,
        "assets": [{ "id": "logo", "w": 8, "h": 8, "e": 1, "u": "", "p": png_url(8, 8, [0, 0, 255, 255]), "sid": "logo" }],
        "slots": {
            "accent": { "p": { "a": 0, "k": [1, 0, 0] } },
            "fade": { "p": { "a": 0, "k": 100 } },
            "pos": { "p": { "a": 0, "k": [80, 45] } },
            "unused": { "p": { "a": 0, "k": [0, 0, 1] } },
            "logo": { "p": { "id": "logo", "w": 8, "h": 8, "e": 1, "u": "", "p": png_url(8, 8, [0, 255, 0, 255]) } },
        },
        "layers": [
            { "ty": 2, "ind": 1, "refId": "logo", "ip": 0, "op": 45, "st": 0, "sr": 1, "ks": ks },
            { "ty": 4, "ind": 2, "ip": 0, "op": 45, "st": 0, "sr": 1, "ks": ks, "shapes": [
                { "ty": "rc", "p": { "a": 0, "k": [80, 45], "sid": "pos" }, "s": { "a": 0, "k": [60, 30] }, "r": { "a": 0, "k": 0 } },
                { "ty": "fl", "c": { "a": 0, "k": [1, 0, 0], "sid": "accent" }, "o": { "a": 0, "k": 100, "sid": "fade" } },
            ] },
        ],
    })
}

/// A graphic plan of `asset` at `time` (`"n/d"`) with `slots`, as `Layer.graphic` carries it.
fn graphic(time: &str, slots: Value) -> GraphicPlan {
    serde_json::from_value(json!({ "asset": "lt1", "time": time, "slots": slots })).unwrap()
}

/// The slot document the look's worker builds for `g` (`fin-workers` `media/lotties.rs`
/// `picture`): its per-frame steps, `fin_graphics::lottie::frame::{begin, texts, slots}`, on one
/// budget from a template just loaded (this one has no text slots, so nothing is drawn).
fn native_slot_document(
    json: &[u8],
    g: &GraphicPlan,
    raster: Size,
    images: &BTreeMap<String, Vec<u8>>,
) -> Option<String> {
    let p = lottie::prepare(json).unwrap();
    let mut held = frame::Held::default();
    let mut b = frame::begin(
        lottie::plan::PLAN_LIMIT,
        raster,
        p.json.as_ref().map_or(json.len(), Vec::len),
    )
    .unwrap();
    let list = lottie::plan::plan_texts(&p, g);
    let no_text = |_: &lottie::TextSlot, _: &str| -> Result<Option<_>, CoreError> {
        unreachable!("no text slots")
    };
    let drawn =
        |_: &lottie::TextSlot,
         _: &str,
         _: &fin_core::layout::TextLayout|
         -> Result<Option<lottie::TextImage>, CoreError> { unreachable!("no text slots") };
    frame::texts(&mut held, &mut b, "k", &p, json, &list, 1.0, no_text, drawn).unwrap();
    let read = |a: &str, _| Ok::<_, CoreError>(images[a].clone());
    frame::slots(&held, &mut b, "s", &p, g, read, |e| e)
        .unwrap()
        .expect("a fresh template applies a document")
        .doc
}

/// One frame of `g` at `raster` on a fresh template: what the worker loads and applies.
fn frame_of<'t>(
    t: &'t mut LottieTemplate,
    g: &GraphicPlan,
    raster: Size,
    images: &BTreeMap<String, Vec<u8>>,
) -> lottie_frame::FrameWork<'t> {
    t.prepare_frame(g, raster, &Fonts::default(), &FetchedFonts::new(), images)
        .unwrap()
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64(bytes: &[u8]) -> String {
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            out.push(if i <= c.len() {
                char::from(B64[((n >> (18 - 6 * i)) & 63) as usize])
            } else {
                '='
            });
        }
    }
    out
}

fn unbase64(text: &str) -> Vec<u8> {
    let val = |c: u8| B64.iter().position(|&b| b == c).expect("base64") as u32;
    let mut out = Vec::new();
    for q in text.as_bytes().chunks(4) {
        let pad = q.iter().filter(|&&c| c == b'=').count();
        let n = q
            .iter()
            .map(|&c| if c == b'=' { 0 } else { val(c) })
            .fold(0u32, |n, v| (n << 6) | v);
        out.extend(&n.to_be_bytes()[1..4 - pad]);
    }
    out
}

const GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/lottie.json");

/// The golden the Node run checks the worker against (`packages/preview/test/lottie-slots.test.ts`):
/// each case's dotLottie file, plan, scale, images, and what the look's worker builds for it (the
/// raster size, the slot document, frames). `FIN_LOTTIE_BLESS=1` rewrites it (refused under `CI`).
fn golden_cases() -> Value {
    let animation = slots_template();
    let archive = dotlottie(&animation);
    let json = animation.to_string().into_bytes();
    let img = png(4, 2, [10, 200, 30, 128]);
    let images: BTreeMap<String, Vec<u8>> = [("img1".to_string(), img.clone())].into();
    let plans = [
        (
            "all_slots",
            graphic(
                "1/30",
                json!({
                    "accent": [0.0, 0.5, 1.0, 1.0], "fade": 40.0, "pos": [30.0, 70.0],
                    "unused": [1.0, 1.0, 0.0, 1.0], "logo": { "asset": "img1" }, "flag": true,
                }),
            ),
            1.37,
        ),
        (
            "colour_only",
            graphic("1/2", json!({ "accent": [0.25, 0.75, 0.125, 1.0] })),
            0.5,
        ),
        (
            "none_bound",
            graphic("7/4", json!({ "unused": [1.0, 0.0, 0.0, 1.0] })),
            2.0,
        ),
    ];
    let cases: Vec<Value> = plans
        .iter()
        .map(|(name, g, scale)| {
            let p = lottie::prepare(&json).unwrap();
            let intrinsic = lottie::plan::intrinsic(&p).unwrap();
            let raster = lottie::plan::raster_size(intrinsic, *scale);
            let frames: Vec<Value> = [45.0f32, 44.5, 10.0]
                .iter()
                .map(|&total| {
                    let n = lottie::frame_index(
                        g.time,
                        Rational::from_int(30),
                        0,
                        i64::from(lottie::plan::frame_count(total)),
                    );
                    json!([total, n])
                })
                .collect();
            json!({
                "name": name,
                "graphic": serde_json::to_string(g).unwrap(),
                "scale": scale,
                "raster": { "width": raster.width, "height": raster.height },
                "display": { "width": intrinsic.width, "height": intrinsic.height },
                "slotDoc": native_slot_document(&json, g, raster, &images),
                "frames": frames,
            })
        })
        .collect();
    json!({
        "note": "6F Task 17: written by `FIN_LOTTIE_BLESS=1 cargo test -p fin-wasm --test lottie_frame`; `archive` and `images` are base64; `slotDoc`, `raster` and `frames` are what the look's worker builds (fin-graphics' lottie-plan)",
        "archive": base64(&archive),
        "images": { "img1": base64(&img) },
        "cases": cases,
    })
}

/// fin-wasm's answers for the golden's cases equal the look's, natively, and the committed
/// golden is current (the Node run holds the wasm32 build to the same file).
#[test]
fn lottie_golden_is_the_look_workers() {
    let want = golden_cases();
    if std::env::var_os("FIN_LOTTIE_BLESS").is_some() {
        assert!(
            std::env::var_os("CI").is_none(),
            "FIN_LOTTIE_BLESS is refused under CI"
        );
        std::fs::write(GOLDEN, serde_json::to_string_pretty(&want).unwrap() + "\n").unwrap();
    }
    let committed: Value = serde_json::from_str(
        &std::fs::read_to_string(GOLDEN)
            .expect("tests/golden/lottie.json (FIN_LOTTIE_BLESS=1 writes it)"),
    )
    .unwrap();
    assert_eq!(
        committed, want,
        "the golden is stale: FIN_LOTTIE_BLESS=1 rewrites it"
    );
    let t = LottieTemplate::open(&unbase64(want["archive"].as_str().unwrap())).unwrap();
    let images: BTreeMap<String, Vec<u8>> = [(
        "img1".to_string(),
        unbase64(want["images"]["img1"].as_str().unwrap()),
    )]
    .into();
    for c in want["cases"].as_array().unwrap() {
        let g: GraphicPlan = serde_json::from_str(c["graphic"].as_str().unwrap()).unwrap();
        let raster = t.raster_size(c["scale"].as_f64().unwrap());
        assert_eq!(
            json!({ "width": raster.width, "height": raster.height }),
            c["raster"],
            "{}",
            c["name"]
        );
        let mut fresh = LottieTemplate::open(&unbase64(want["archive"].as_str().unwrap())).unwrap();
        let doc = frame_of(&mut fresh, &g, raster, &images)
            .slots
            .unwrap()
            .expect("a fresh template applies a document");
        assert_eq!(json!(doc), c["slotDoc"], "{}", c["name"]);
        for f in c["frames"].as_array().unwrap() {
            assert_eq!(
                json!(t.frame(&g, f[0].as_f64().unwrap() as f32)),
                f[1],
                "{}",
                c["name"]
            );
        }
    }
    // The cases reach what they are for: every kind set, the unbound and the bool left out, the
    // default image slot and an unbound one never sent; and one case with no document at all.
    let all: Value = serde_json::from_str(want["cases"][0]["slotDoc"].as_str().unwrap()).unwrap();
    let mut ids: Vec<&String> = all.as_object().unwrap().keys().collect();
    ids.sort();
    assert_eq!(ids, ["accent", "fade", "logo", "pos"]);
    assert_eq!(want["cases"][2]["slotDoc"], Value::Null);
    // An image slot whose asset was not fetched is the look's ORIGINALS_MISSING.
    let g: GraphicPlan =
        serde_json::from_str(want["cases"][0]["graphic"].as_str().unwrap()).unwrap();
    let mut fresh = LottieTemplate::open(&unbase64(want["archive"].as_str().unwrap())).unwrap();
    let e = frame_of(&mut fresh, &g, Size::new(10, 10), &BTreeMap::new())
        .slots
        .unwrap_err();
    assert_eq!(
        (e.code.as_ref(), e.details["reason"].as_str()),
        ("ORIGINALS_MISSING", Some("missing"))
    );
    assert_eq!(
        t.image_assets(&g),
        [("logo".to_string(), "img1".to_string())]
    );
}

/// The template is the dotLottie file's first animation, read by the probe's reader: a file
/// that is not one is the probe's refusal, without a path.
#[test]
fn template_read_from_the_dotlottie_file() {
    let animation = slots_template();
    let t = LottieTemplate::open(&dotlottie(&animation)).unwrap();
    assert_eq!(t.intrinsic(), Size::new(160, 90));
    let e = LottieTemplate::open(animation.to_string().as_bytes())
        .err()
        .unwrap();
    assert_eq!(e.code, "UNSUPPORTED_CONTAINER");
    assert!(e.details.get("path").is_none());
    assert!(
        e.details["reason"]
            .as_str()
            .unwrap()
            .contains("not a dotLottie archive")
    );
}

// ---- Text slots ----

/// `fin-testfonts`' sans, pinned: the fetched files and the project's pins.
fn pinned_sans() -> (FetchedFonts, Fonts, String) {
    let data = fin_testfonts::test_sans();
    let sha = fin_wasm::core::fonts::sha256_hex(&data);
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
    let mut pins = Fonts::default();
    pins.pins
        .insert(font_key(&info.family, info.weight, info.italic), pin);
    let mut fonts = FetchedFonts::new();
    fonts.insert(&sha, data).unwrap();
    (fonts, pins, info.family)
}

/// A template whose one text layer's document is the text slot `title` (point text).
fn text_template(family: &str) -> Value {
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
}

#[test]
fn text_slot_image_from_fin_captions() {
    let (fonts, pins, family) = pinned_sans();
    let t = LottieTemplate::open(&dotlottie(&text_template(&family))).unwrap();
    let g = graphic("0", json!({ "title": "Hello there" }));
    // At 1.5× the raster is the ladder step; the text is drawn at twice its scale.
    let raster = t.raster_size(1.5);
    let mut t = t;
    let body = t
        .prepare_frame(&g, raster, &pins, &fonts, &BTreeMap::new())
        .unwrap()
        .load
        .expect("a first frame loads");
    let v: Value = serde_json::from_slice(&body).unwrap();
    let asset = v["assets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == lottie::image_sid("title"))
        .unwrap();
    let url = asset["p"].as_str().unwrap();
    let png = unbase64(url.strip_prefix("data:image/png;base64,").unwrap());
    let got = fin_graphics::image::decode(&png, &Default::default()).unwrap();

    // fin-captions' raster of the same text, laid out by fin-text over the same files.
    let p = lottie::prepare(&text_template(&family).to_string().into_bytes()).unwrap();
    let slot = &p.texts[0];
    let words = lottie::TextDoc::words("Hello there");
    let req = lottie::text_request(&slot.doc, words.clone(), &p.fonts, &pins).unwrap();
    let m = fin_text::Measurer::new(Arc::new(fonts.clone()));
    let Measured::Layout(layout) = m.measure(&req).unwrap() else {
        panic!("the font is present")
    };
    let shaped = fin_captions::shaped_text(m.shape(&req).unwrap()).unwrap();
    let origin = lottie::layout_origin(&slot.doc, &layout);
    let plan = lottie::caption_plan(&slot.doc, &words, layout);
    let k = lottie::plan::text_scale(f64::from(raster.width) / 300.0, fin_captions::MAX_SCALE);
    assert_eq!(k, 2.0 * f64::from(raster.width) / 300.0);
    let want = fin_captions::raster(&plan, &shaped, &fonts, k).unwrap();
    assert!(
        want.rgba8.iter().any(|&b| b != 0),
        "the caption raster draws"
    );
    assert_eq!((got.width, got.height), (want.size.width, want.size.height));
    assert_eq!(
        got.rgba8_premultiplied, want.rgba8,
        "the injected image is fin-captions' raster, byte for byte"
    );
    // Placed where the look places it: its top-left at the layout's origin plus the raster's own
    // (in the text layer's space), at 1/k of the image's pixels per unit.
    let layer = v["layers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["refId"] == lottie::image_sid("title"))
        .expect("the text's image layer");
    let at = [origin[0] + want.origin[0], origin[1] + want.origin[1]];
    assert_eq!(layer["ks"]["p"]["k"], json!([at[0], at[1], 0.0]));
    assert_eq!(layer["ks"]["s"]["k"], json!([100.0 / k, 100.0 / k, 100.0]));
    // The key the worker reloads by follows the text and the raster, as the look's.
    let k1 = t.texts_key(&g, raster, &pins);
    assert_ne!(
        k1,
        t.texts_key(&graphic("0", json!({ "title": "Bye" })), raster, &pins)
    );
    assert_ne!(k1, t.texts_key(&g, t.raster_size(3.0), &pins));
    assert_eq!(
        k1,
        t.texts_key(
            &graphic("1/3", json!({ "title": "Hello there" })),
            raster,
            &pins
        )
    );
    // A family the project does not pin: the look's FONT_UNPINNED.
    let e = t
        .prepare_frame(&g, raster, &Fonts::default(), &fonts, &BTreeMap::new())
        .unwrap_err();
    assert_eq!(e.code, "FONT_UNPINNED");
}

#[test]
fn render_size_from_ladder_not_rect() {
    let t = LottieTemplate::open(&dotlottie(&slots_template())).unwrap();
    // The ladder of the effective scale (6D Decision 3), whatever size the page shows it at.
    for scale in [0.1, 0.5, 1.0, 1.05, 1.1, 1.37, 4.0, 1000.0] {
        let want = fin_media::raster::ladder_size(Size::new(160, 90), scale, 8192);
        assert_eq!(t.raster_size(scale), want, "scale {scale}");
    }
    assert_eq!(t.raster_size(1.0), Size::new(160, 90));
    assert_eq!(t.raster_size(1.05), t.raster_size(1.1));
    // At most 8192 a side, as the look's.
    assert_eq!(t.raster_size(1000.0).width, 8192);
}

#[test]
fn size_classes_gate_as_the_looks() {
    use fin_media::jobs::{TemplateChecked, TemplateSizeRefusal};
    let checked = |side, refused: Option<u32>| TemplateChecked {
        fingerprint: String::new(),
        blake3: String::new(),
        side,
        refused: refused.map(|side| TemplateSizeRefusal {
            side,
            reason: "memory".into(),
        }),
    };
    // The base check (256) covers a raster up to 256 a side; 1024 covers up to 1024.
    assert!(lottie_frame::size_gate(Size::new(256, 100), &checked(256, None)).is_ok());
    assert!(lottie_frame::size_gate(Size::new(900, 1000), &checked(1024, None)).is_ok());
    let e = lottie_frame::size_gate(Size::new(300, 100), &checked(256, None)).unwrap_err();
    assert_eq!(
        (e.code.as_ref(), &e.details),
        (
            "TEMPLATE_UNCHECKED",
            &json!({ "reason": "sizeUnchecked", "side": 1024, "retryable": true })
        )
    );
    let e = lottie_frame::size_gate(Size::new(5000, 100), &checked(1024, Some(4096))).unwrap_err();
    assert_eq!(
        (e.code.as_ref(), &e.details),
        (
            "TEMPLATE_INVALID",
            &json!({ "reason": "memory", "side": 4096 })
        )
    );
    let e = lottie_frame::size_gate(Size::new(2000, 100), &checked(1024, Some(4096))).unwrap_err();
    assert_eq!(e.details["side"], 2048);
}

// ---- One budget per frame (review B2) ----

/// A template with a text slot (`title`) and an image slot (`logo`): what a frame holds is the
/// texts' images and the slots' images together, as the look's one budget counts them.
fn texts_and_images_template(family: &str) -> Value {
    let mut t = text_template(family);
    t["assets"] = json!([{ "id": "logo", "w": 8, "h": 8, "e": 1, "u": "", "p": png_url(8, 8, [0, 0, 255, 255]), "sid": "logo" }]);
    let ks = json!({ "o": { "a": 0, "k": 100 }, "r": { "a": 0, "k": 0 }, "p": { "a": 0, "k": [0, 0, 0] },
                     "a": { "a": 0, "k": [0, 0, 0] }, "s": { "a": 0, "k": [100, 100, 100] } });
    t["layers"].as_array_mut().unwrap().push(json!({ "ty": 2, "ind": 2, "refId": "logo", "ip": 0, "op": 10, "st": 0, "sr": 1, "ks": ks }));
    t["slots"]["logo"] = json!({ "p": { "id": "logo", "w": 8, "h": 8, "e": 1, "u": "", "p": png_url(8, 8, [0, 255, 0, 255]) } });
    t
}

/// Whether one frame of `g` at `raster` fits a budget of `limit`: the template loaded with its
/// texts, then its slot document, as the worker asks for them.
fn frame_fits(
    json: &Value,
    g: &GraphicPlan,
    raster: Size,
    limit: u64,
    pins: &Fonts,
    fonts: &FetchedFonts,
    images: &BTreeMap<String, Vec<u8>>,
) -> Result<(), CoreError> {
    let t = LottieTemplate::open(&dotlottie(json))
        .unwrap()
        .with_limit(limit);
    let mut t = t;
    t.prepare_frame(g, raster, pins, fonts, images)?
        .slots
        .map(|_| ())
}

/// The least limit (by halving) at which `fits` holds.
fn least_limit(fits: impl Fn(u64) -> bool) -> u64 {
    let (mut lo, mut hi) = (0u64, plan_limit());
    assert!(fits(hi));
    while lo + 1 < hi {
        let mid = lo + (hi - lo) / 2;
        if fits(mid) { hi = mid } else { lo = mid }
    }
    hi
}

fn plan_limit() -> u64 {
    lottie::plan::PLAN_LIMIT
}

#[test]
fn texts_and_image_slots_share_one_frame_budget() {
    let (fonts, pins, family) = pinned_sans();
    let json = texts_and_images_template(&family);
    let images: BTreeMap<String, Vec<u8>> =
        [("img1".to_string(), png(512, 512, [9, 9, 9, 255]))].into();
    let raster = Size::new(300, 100);
    let texts_only = graphic("0", json!({ "title": "Hello there" }));
    let images_only = graphic("0", json!({ "title": "", "logo": { "asset": "img1" } }));
    let both = graphic(
        "0",
        json!({ "title": "Hello there", "logo": { "asset": "img1" } }),
    );
    let t = least_limit(|limit| {
        frame_fits(&json, &texts_only, raster, limit, &pins, &fonts, &images).is_ok()
    });
    let i = least_limit(|limit| {
        frame_fits(&json, &images_only, raster, limit, &pins, &fonts, &images).is_ok()
    });
    // Each alone fits a budget the two together do not: one frame holds both.
    let b = least_limit(|limit| {
        frame_fits(&json, &both, raster, limit, &pins, &fonts, &images).is_ok()
    });
    eprintln!("texts {t} images {i} both {b}");
    assert!(b > t.max(i), "texts {t} images {i} both {b}");
    let limit = t.max(i);
    let e = frame_fits(&json, &both, raster, limit, &pins, &fonts, &images).unwrap_err();
    assert_eq!(
        (e.code.as_ref(), e.details["limit"].as_str()),
        ("MEDIA_LIMIT", Some("lottieBytes")),
        "{e:?}"
    );
    assert!(frame_fits(&json, &both, raster, plan_limit(), &pins, &fonts, &images).is_ok());
}

/// The other half of one budget per frame (review B2, re-check 4): a second frame with the same
/// texts and a new slot document holds what the loaded template keeps and what the document
/// applied before keeps (it stays until the new one replaces it), as the look's `with_texts`.
#[test]
fn second_frame_reserves_what_the_loaded_template_keeps() {
    let (fonts, pins, family) = pinned_sans();
    let json = texts_and_images_template(&family);
    let archive = dotlottie(&json);
    let a = png(256, 128, [9, 9, 9, 255]);
    let images: BTreeMap<String, Vec<u8>> = [
        ("a".to_string(), a),
        ("b".to_string(), png(64, 64, [1, 2, 3, 255])),
    ]
    .into();
    let raster = Size::new(300, 100);
    let text = "Hello there";
    let with = |logo: Option<&str>| {
        graphic(
            "0",
            match logo {
                Some(asset) => json!({ "title": text, "logo": { "asset": asset } }),
                None => json!({ "title": text }),
            },
        )
    };
    let second = |first: &GraphicPlan| {
        let mut t = LottieTemplate::open(&archive).unwrap();
        let w = t
            .prepare_frame(first, raster, &pins, &fonts, &images)
            .unwrap();
        assert!(w.load.is_some() && w.slots.is_ok());
        let w = t
            .prepare_frame(&with(Some("b")), raster, &pins, &fonts, &images)
            .unwrap();
        assert!(w.load.is_none(), "the same texts load nothing");
        assert!(
            matches!(w.slots, Ok(Some(Some(_)))),
            "a new document is applied"
        );
        w.used
    };
    // After a document with image `a`, the second frame also holds what that document keeps:
    // exactly `a`'s kept slots cost more than after a frame that applied no image.
    let after_a = second(&with(Some("a")));
    let after_none = second(&with(None));
    let kept_a = fin_graphics::lottie::budget::kept_slots_cost(&[Size::new(256, 128)]);
    assert_eq!(after_a - after_none, kept_a);
    // And what the loaded template keeps: its texts' image (in its JSON, `kept_cost`), beyond the
    // same frames with no text drawn (both after a document with image `a`).
    let mut t = LottieTemplate::open(&archive).unwrap();
    let blank = |logo: &str| graphic("0", json!({ "title": "", "logo": { "asset": logo } }));
    t.prepare_frame(&blank("a"), raster, &pins, &fonts, &images)
        .unwrap();
    let no_texts = t
        .prepare_frame(&blank("b"), raster, &pins, &fonts, &images)
        .unwrap()
        .used;
    assert!(
        after_a > no_texts,
        "the drawn text's kept image is held too: {after_a} vs {no_texts}"
    );
}

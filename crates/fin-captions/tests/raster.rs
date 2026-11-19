//! The caption raster (6D Task 19, Decision 18): background boxes, stroke under fill, the
//! active word's highlight, the output scale, the plan check, and the T0 hashes.
//!
//! The hashes in `golden/captions.json` hold on every architecture and on `wasm32-wasip1`
//! (CI's wasm step runs this crate's tests): the raster is cross-architecture T0 (plan
//! Decision 25). The `real-*` cases draw the catalog's Noto Sans from the warmed cache
//! `FIN_FONT_CACHE` (skipped with a notice when it is absent; with `FIN_REQUIRE_FONTS=1` a
//! missing cache fails). `FIN_CAPTIONS_BLESS=1` rewrites the golden (native only).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use fin_captions::{CaptionRaster, FontBytes, RasterCache, raster};
use fin_core::eval::{CaptionPaint, CaptionPlan, PaintBox, PaintStroke, WordPlan};
use fin_core::layout::{
    Align, FaceRef, Measured, TextLayout, TextMeasurer, TextRequest, TextStyle,
};
use fin_core::time::Rational;
use fin_text::{Measurer, ShapedText};
use sha2::{Digest, Sha256};

const GOLDEN: &str = include_str!("golden/captions.json");
const GOLDEN_PATH: &str = "tests/golden/captions.json";

/// Noto Sans Regular, as the font catalog pins it (`fin-text/tests/corpus/real.json`).
const NOTO_SANS: &str = "f3961a9cde016d41a4879aecda1474d3a36d6bf54fa0e4643de029cc2248b0e8";
/// Inter Variable (one file, `wght` 100–900), as the font catalog pins it.
const INTER_VARIABLE: &str = "4989b125924991b90d05b2d16e0e388c48f7d5bb8b30539bbf9c755278d0ccaf";

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Bytes by SHA-256, held in memory.
#[derive(Default)]
struct MapBytes(BTreeMap<String, Arc<[u8]>>);

impl MapBytes {
    fn add(&mut self, bytes: Vec<u8>) -> String {
        let sha = sha256_hex(&bytes);
        self.0.insert(sha.clone(), bytes.into());
        sha
    }
}

impl FontBytes for MapBytes {
    fn get(&self, sha256: &str) -> Option<Arc<[u8]>> {
        self.0.get(sha256).cloned()
    }
}

fn required() -> bool {
    std::env::var("FIN_REQUIRE_FONTS").is_ok_and(|v| v == "1")
}

/// A catalog font from the warmed cache, or `None` (with a notice; a failure under
/// `FIN_REQUIRE_FONTS=1`).
fn cached(sha: &str) -> Option<Vec<u8>> {
    let Some(dir) = std::env::var_os("FIN_FONT_CACHE").map(PathBuf::from) else {
        assert!(
            !required(),
            "FIN_REQUIRE_FONTS=1: FIN_FONT_CACHE is not set"
        );
        eprintln!("raster: real fonts skipped: FIN_FONT_CACHE is not set");
        return None;
    };
    let Ok(data) = std::fs::read(dir.join(sha)) else {
        assert!(
            !required(),
            "FIN_REQUIRE_FONTS=1: {sha} is not in the cache"
        );
        eprintln!("raster: real fonts skipped: {sha} is not in the cache");
        return None;
    };
    assert_eq!(sha256_hex(&data), sha, "the cache file's SHA-256 differs");
    Some(data)
}

fn noto() -> Option<Vec<u8>> {
    cached(NOTO_SANS)
}

#[derive(Clone, Copy, PartialEq)]
enum Font {
    TestSans,
    Noto,
    /// Inter Variable at the given `wght`.
    Inter(u16),
}

/// One drawn caption: its words, which is spoken, its style and paint, and the scale.
#[derive(Clone)]
struct Case {
    font: Font,
    words: &'static [&'static str],
    active: Option<usize>,
    size: f64,
    max_width: Option<f64>,
    paint: CaptionPaint,
    scale: f64,
}

const WORDS: &[&str] = &["Hello", "caption", "world"];
const FILL: [f64; 4] = [1.0, 0.9, 0.2, 1.0];
const STROKE: [f64; 4] = [0.0, 0.0, 0.0, 1.0];
const BOX: [f64; 4] = [0.1, 0.1, 0.1, 0.6];
const HIGHLIGHT: [f64; 4] = [0.2, 0.8, 1.0, 1.0];

fn paint(stroke: bool, background: bool, highlight: bool) -> CaptionPaint {
    CaptionPaint {
        color: FILL,
        stroke: stroke.then_some(PaintStroke {
            color: STROKE,
            width: 3.0,
        }),
        background: background.then_some(PaintBox {
            color: BOX,
            padding: 10.0,
            radius: 12.0,
        }),
        highlight: highlight.then_some(HIGHLIGHT),
        origin: [100.25, 600.5],
    }
}

/// Test-font cases: "Hello caption" on the first line, "world" on the second (48 px, 300 px
/// wide).
fn generated(stroke: bool, background: bool, highlight: bool, scale: f64) -> Case {
    Case {
        font: Font::TestSans,
        words: WORDS,
        active: highlight.then_some(1),
        size: 48.0,
        max_width: Some(300.0),
        paint: paint(stroke, background, highlight),
        scale,
    }
}

/// Two lines of Noto Sans at 64 px on a 1080p frame: stroke, box and a highlighted word.
fn real_two_lines() -> Case {
    let mut p = paint(true, true, true);
    p.stroke = Some(PaintStroke {
        color: STROKE,
        width: 4.0,
    });
    p.origin = [210.0, 820.0];
    Case {
        font: Font::Noto,
        words: &[
            "The", "quick", "brown", "fox", "jumps", "over", "the", "lazy", "dog",
        ],
        active: Some(4),
        size: 64.0,
        max_width: Some(1500.0 * 0.6),
        paint: p,
        scale: 1.0,
    }
}

/// The named T0 cases, in golden order.
fn cases() -> Vec<(&'static str, Case)> {
    vec![
        ("fill-only", generated(false, false, false, 1.0)),
        ("stroke-under-fill", generated(true, false, false, 1.0)),
        ("background-box-rounded", generated(false, true, false, 1.0)),
        ("highlight-active-word", generated(false, false, true, 1.0)),
        ("scale-two", generated(true, true, true, 2.0)),
        ("real-two-lines-1080", real_two_lines()),
        ("real-bold-variable", bold_variable()),
        ("pill-box", pill()),
        ("one-glyph-one-line", one_glyph()),
    ]
}

/// The plan, the shaped glyphs and the fonts of `case`; `None` when its real font is absent.
fn prepare(case: &Case) -> Option<(CaptionPlan, ShapedText, MapBytes)> {
    let mut bytes = MapBytes::default();
    let data = match case.font {
        Font::TestSans => fin_testfonts::test_sans(),
        Font::Noto => noto()?,
        Font::Inter(_) => cached(INTER_VARIABLE)?,
    };
    let weight = match case.font {
        Font::Inter(w) => w,
        _ => fin_text::font_info(&data).unwrap()[0].weight,
    };
    let sha = bytes.add(data.clone());
    let info = fin_text::font_info(&data).unwrap().remove(0);
    let face = FaceRef {
        sha256: sha,
        face: 0,
        family: info.family.clone(),
        weight,
        italic: info.italic,
    };
    let req = TextRequest {
        words: case.words.iter().map(|w| w.to_string()).collect(),
        style: TextStyle {
            family: info.family,
            weight,
            italic: false,
            size: case.size,
            line_height: 1.25,
            letter_spacing: 0.0,
            align: Align::Center,
        },
        faces: vec![face],
        max_width: case.max_width,
        max_lines: None,
    };
    let fonts = Arc::new(bytes);
    let m = Measurer::new(fonts.clone());
    let Measured::Layout(layout) = m.measure(&req).unwrap() else {
        panic!("the font is present")
    };
    let shaped = fin_captions::shaped_text(m.shape(&req).unwrap()).unwrap();
    let words = case
        .words
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let start = Rational::new(i as i64, 2).unwrap();
            let end = Rational::new(i as i64 + 1, 2).unwrap();
            WordPlan::still(w.to_string(), start, end, case.active == Some(i))
        })
        .collect();
    let plan = CaptionPlan {
        words,
        style: "default".into(),
        paint: case.paint.clone(),
        layout: Some(layout),
        unmeasured: None,
    };
    drop(m);
    let fonts = Arc::try_unwrap(fonts)
        .ok()
        .expect("the measurer is dropped");
    Some((plan, shaped, fonts))
}

fn draw(case: &Case) -> Option<(CaptionRaster, CaptionPlan, ShapedText)> {
    let (plan, shaped, fonts) = prepare(case)?;
    let r = raster(&plan, &shaped, &fonts, case.scale).unwrap();
    Some((r, plan, shaped))
}

/// The T0 hash: BLAKE3 of the size, the origin's bits and the bytes.
fn hash(r: &CaptionRaster) -> String {
    let mut h = blake3::Hasher::new();
    h.update(b"fin-captions raster v1\0");
    h.update(&r.size.width.to_le_bytes());
    h.update(&r.size.height.to_le_bytes());
    h.update(&r.origin[0].to_bits().to_le_bytes());
    h.update(&r.origin[1].to_bits().to_le_bytes());
    h.update(&r.rgba8);
    h.finalize().to_hex().to_string()
}

fn golden() -> BTreeMap<String, String> {
    let v: serde_json::Value = serde_json::from_str(GOLDEN).unwrap();
    serde_json::from_value(v["hashes"].clone()).unwrap()
}

fn blessing() -> bool {
    std::env::var("FIN_CAPTIONS_BLESS").is_ok_and(|v| v == "1")
}

/// Asserts `name`'s hash against the golden (unless blessing).
fn assert_t0(name: &str, r: &CaptionRaster) {
    if blessing() {
        return;
    }
    let expected = golden();
    let want = expected
        .get(name)
        .unwrap_or_else(|| panic!("{name}: no golden (bless with FIN_CAPTIONS_BLESS=1)"));
    assert_eq!(&hash(r), want, "{name}: the raster moved");
}

/// Quantises like the raster: `round(v × 255)`, clamped.
fn q(v: f64) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

fn premul(c: [f64; 4]) -> [u8; 4] {
    [q(c[0] * c[3]), q(c[1] * c[3]), q(c[2] * c[3]), q(c[3])]
}

/// The pixel covering frame point `(x, y)`, or transparent outside the bitmap.
fn at(r: &CaptionRaster, scale: f64, x: f64, y: f64) -> [u8; 4] {
    let px = ((x - r.origin[0]) * scale).floor();
    let py = ((y - r.origin[1]) * scale).floor();
    if px < 0.0 || py < 0.0 || px >= f64::from(r.size.width) || py >= f64::from(r.size.height) {
        return [0; 4];
    }
    let i = (py as usize * r.size.width as usize + px as usize) * 4;
    r.rgba8[i..i + 4].try_into().unwrap()
}

/// Frame px of the centre of word `w`'s glyph `g` (a `TestSans` rectangle: 50 units in from
/// each side of its advance, 0…700 units above the baseline).
fn glyph_centre(
    plan: &CaptionPlan,
    shaped: &ShapedText,
    w: usize,
    g: usize,
    advance: f64,
) -> (f64, f64) {
    let glyph = &shaped.words[w].glyphs[g];
    let em = f64::from(glyph.size) / 1000.0;
    let x = plan.paint.origin[0] + f64::from(glyph.x) + advance / 2.0 * em;
    let y = plan.paint.origin[1] + f64::from(glyph.y) - 350.0 * em;
    (x, y)
}

fn layout(plan: &CaptionPlan) -> &TextLayout {
    plan.layout.as_ref().unwrap()
}

#[test]
fn fill_only_t0() {
    let case = generated(false, false, false, 1.0);
    let (r, plan, shaped) = draw(&case).unwrap();
    assert_eq!(layout(&plan).lines.len(), 2, "two lines");
    assert_eq!(r.rgba8.len(), (r.size.width * r.size.height * 4) as usize);
    // 'H' (650 units) is filled; the 4.8 px gap between 'H' and 'e' is empty.
    let (x, y) = glyph_centre(&plan, &shaped, 0, 0, 650.0);
    assert_eq!(at(&r, 1.0, x, y), premul(FILL), "inside H");
    let em = 48.0 / 1000.0;
    let gap = plan.paint.origin[0] + f64::from(shaped.words[0].glyphs[0].x) + 650.0 * em;
    assert_eq!(at(&r, 1.0, gap, y), [0; 4], "between H and e");
    // The bitmap starts within a pixel of the first ink.
    let first = layout(&plan).lines.iter().map(|l| l.x).min().unwrap();
    let ink_left = plan.paint.origin[0] + f64::from(first) / 64.0;
    assert!(
        (r.origin[0] - ink_left).abs() < 1.0,
        "{} vs {ink_left}",
        r.origin[0]
    );
    assert_t0("fill-only", &r);
}

#[test]
fn stroke_under_fill_t0() {
    let case = generated(true, false, false, 1.0);
    let (r, plan, shaped) = draw(&case).unwrap();
    let (x, y) = glyph_centre(&plan, &shaped, 0, 0, 650.0);
    assert_eq!(
        at(&r, 1.0, x, y),
        premul(FILL),
        "the fill is drawn over the stroke"
    );
    // The gap between 'H' and 'e' (4.8 px) is inside both glyphs' 3 px outlines.
    let em = 48.0 / 1000.0;
    let gap = plan.paint.origin[0] + f64::from(shaped.words[0].glyphs[0].x) + 650.0 * em;
    assert_eq!(
        at(&r, 1.0, gap, y),
        premul(STROKE),
        "the outline fills the gap"
    );
    // The outline reaches 3 px outside the ink: the bitmap is wider than the fill-only one.
    let (plain, _, _) = draw(&generated(false, false, false, 1.0)).unwrap();
    assert!(
        r.size.width >= plain.size.width + 6,
        "{:?} vs {:?}",
        r.size,
        plain.size
    );
    assert_t0("stroke-under-fill", &r);
}

#[test]
fn background_box_rounded_t0() {
    let case = generated(false, true, false, 1.0);
    let (r, plan, shaped) = draw(&case).unwrap();
    let line = &layout(&plan).lines[0];
    let [ox, oy] = plan.paint.origin;
    let (left, top) = (
        ox + f64::from(line.x) / 64.0,
        oy + f64::from(line.top) / 64.0,
    );
    let right = left + f64::from(line.width) / 64.0;
    // Inside the box above the glyphs (the line's top 3 px; the ink starts ~10.8 px down).
    let mid = (left + right) / 2.0;
    assert_eq!(
        at(&r, 1.0, mid, top + 1.5),
        premul(BOX),
        "box above the ink"
    );
    // Inside the padding, left of the ink.
    assert_eq!(at(&r, 1.0, left - 5.0, top + 30.0), premul(BOX), "padding");
    // The padded box's own corner is cut by the 12 px radius.
    assert_eq!(
        at(&r, 1.0, left - 10.0 + 0.5, top - 10.0 + 0.5),
        [0; 4],
        "rounded corner"
    );
    // The fill is over the box.
    let (x, y) = glyph_centre(&plan, &shaped, 0, 0, 650.0);
    assert_eq!(at(&r, 1.0, x, y), premul(FILL), "fill over the box");
    // The bitmap is the padded box: 10 px around the widest line's ink.
    assert_eq!(r.origin[0], (left - 10.0).floor(), "left edge");
    assert_t0("background-box-rounded", &r);
}

#[test]
fn highlight_active_word_t0() {
    let case = generated(false, false, true, 1.0);
    let (r, plan, shaped) = draw(&case).unwrap();
    assert!(plan.words[1].active);
    // "caption" ('c', 500 units) takes the highlight; "Hello" and "world" keep the colour.
    let (x, y) = glyph_centre(&plan, &shaped, 1, 0, 500.0);
    assert_eq!(at(&r, 1.0, x, y), premul(HIGHLIGHT), "the spoken word");
    let (x, y) = glyph_centre(&plan, &shaped, 0, 0, 650.0);
    assert_eq!(at(&r, 1.0, x, y), premul(FILL), "a word not spoken");
    let (x, y) = glyph_centre(&plan, &shaped, 2, 0, 800.0);
    assert_eq!(at(&r, 1.0, x, y), premul(FILL), "the next line");
    // An animation's colour wins over the highlight.
    let (mut plan2, shaped2, fonts) = prepare(&case).unwrap();
    plan2.words[1].color = Some([1.0, 0.0, 0.0, 1.0]);
    let r2 = raster(&plan2, &shaped2, &fonts, 1.0).unwrap();
    let (x, y) = glyph_centre(&plan2, &shaped2, 1, 0, 500.0);
    assert_eq!(
        at(&r2, 1.0, x, y),
        [255, 0, 0, 255],
        "the word's own colour"
    );
    assert_t0("highlight-active-word", &r);
}

#[test]
fn scale_two_t0() {
    let (one, _, _) = draw(&generated(true, true, true, 1.0)).unwrap();
    let case = generated(true, true, true, 2.0);
    let (r, plan, shaped) = draw(&case).unwrap();
    // Twice the pixels each way (± the snapping of either edge), at the same place.
    for (a, b) in [
        (r.size.width, one.size.width),
        (r.size.height, one.size.height),
    ] {
        assert!(a.abs_diff(2 * b) <= 2, "{:?} vs 2 × {:?}", r.size, one.size);
    }
    assert!((r.origin[0] - one.origin[0]).abs() <= 1.0);
    assert!((r.origin[1] - one.origin[1]).abs() <= 1.0);
    // Pixels land where the frame position says, at the output scale.
    let (x, y) = glyph_centre(&plan, &shaped, 0, 0, 650.0);
    assert_eq!(at(&r, 2.0, x, y), premul(FILL), "inside H");
    let (x, y) = glyph_centre(&plan, &shaped, 1, 0, 500.0);
    assert_eq!(at(&r, 2.0, x, y), premul(HIGHLIGHT), "the spoken word");
    assert_t0("scale-two", &r);
}

/// The test-font block with a box radius past half the line's height: a pill.
fn pill() -> Case {
    let mut c = generated(false, true, false, 1.0);
    c.paint.background.as_mut().unwrap().radius = 500.0;
    c
}

/// One glyph on one line, stroked and boxed: each layer is one mask (the direct path).
fn one_glyph() -> Case {
    Case {
        words: &["W"],
        ..generated(true, true, false, 1.0)
    }
}

/// One wide word of Inter Variable at `wght` 700, fill only.
fn bold_variable() -> Case {
    let mut p = paint(false, false, false);
    p.origin = [64.0, 400.0];
    Case {
        font: Font::Inter(700),
        words: &["HAMBURGEFONSTIV"],
        active: None,
        size: 96.0,
        max_width: None,
        paint: p,
        scale: 1.0,
    }
}

/// A variable face is drawn at the weight it was measured at: the bitmap's ink is the plan's
/// word box (to the snapping of either edge). Drawn at the default instance (`wght` 400), the
/// Regular outlines inside Bold advances are about 7 px narrower than the box (973 px against 979.73 at 96 px).
#[test]
fn bold_variable_face_t0() {
    let Some((r, plan, _)) = draw(&bold_variable()) else {
        return;
    };
    let word = &layout(&plan).words[0];
    let ink = f64::from(word.width) / 64.0;
    let left = plan.paint.origin[0] + f64::from(word.x) / 64.0;
    assert!(
        (f64::from(r.size.width) - ink).abs() <= 2.0,
        "drawn {} px wide, the bold box is {ink:.2} px",
        r.size.width
    );
    assert!(
        (r.origin[0] - left).abs() <= 1.0,
        "{} vs {left}",
        r.origin[0]
    );
    assert_t0("real-bold-variable", &r);
}

#[test]
fn glyph_boxes_match_plan() {
    let (plan, shaped, fonts) = prepare(&generated(false, false, false, 1.0)).unwrap();
    fin_captions::check_plan(&plan, &shaped).unwrap();
    // One word's box moved by one px: the layout is not the one these glyphs make.
    let mut moved = plan.clone();
    moved.layout.as_mut().unwrap().words[1].x += 64;
    let e = raster(&moved, &shaped, &fonts, 1.0).unwrap_err();
    assert_eq!(e.code, "PLAN_MISMATCH", "{e:?}");
    assert_eq!(e.details["reason"], "glyphs");
    assert_eq!(e.details["word"], 1);
    // A word too many or too few is a mismatch too.
    let mut fewer = shaped.clone();
    fewer.words.pop();
    let e = raster(&plan, &fewer, &fonts, 1.0).unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["reason"]),
        ("PLAN_MISMATCH", &"glyphs".into())
    );
    // A plan that was never measured is not drawn.
    let mut unmeasured = plan.clone();
    unmeasured.layout = None;
    let e = raster(&unmeasured, &shaped, &fonts, 1.0).unwrap_err();
    assert_eq!(e.code, "CAPTIONS_UNMEASURED", "{e:?}");
    // A font the provider lacks.
    let e = raster(&plan, &shaped, &MapBytes::default(), 1.0).unwrap_err();
    assert_eq!(e.code, "CAPTIONS_UNMEASURED", "{e:?}");
    assert_eq!(e.details["reason"], "fontMissing");
    assert_eq!(
        e.details["keys"][0],
        shaped.words[0].glyphs[0].font.as_str()
    );
    // Scales outside (0, MAX_SCALE].
    for s in [
        0.0,
        -1.0,
        f64::NAN,
        f64::INFINITY,
        fin_captions::MAX_SCALE * 2.0,
    ] {
        let e = raster(&plan, &shaped, &fonts, s).unwrap_err();
        assert_eq!(e.code, "INVALID_RANGE", "scale {s}");
    }
    // A box too large to draw is refused before it is drawn.
    let mut huge = plan.clone();
    huge.paint.background = Some(PaintBox {
        color: BOX,
        padding: 1.0e7,
        radius: 0.0,
    });
    let e = raster(&huge, &shaped, &fonts, 1.0).unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["limit"]),
        ("MEDIA_LIMIT", &"captionRaster".into())
    );
    // Spec §17: `MEDIA_LIMIT {limit, value}`, the value in pixels.
    let value = e.details["value"].as_f64().expect("a value");
    assert!(value > fin_captions::MAX_RASTER_PIXELS as f64, "{e:?}");
    // An origin whose output position f32 cannot hold to a fraction of a pixel.
    let mut far = plan.clone();
    far.paint.origin = [1.0e9, 0.0];
    let e = raster(&far, &shaped, &fonts, 1.0).unwrap_err();
    assert_eq!(e.code, "INVALID_RANGE", "{e:?}");
}

/// A radius past half a line box's height rounds each end into a half disc (radius = h/2 on
/// both axes), not an ellipse.
#[test]
fn pill_box_radius_clamped_t0() {
    let (r, plan, _) = draw(&pill()).unwrap();
    let line = &layout(&plan).lines[0];
    let [ox, oy] = plan.paint.origin;
    let (left, top) = (
        ox + f64::from(line.x) / 64.0 - 10.0,
        oy + f64::from(line.top) / 64.0 - 10.0,
    );
    let h = f64::from(line.height) / 64.0 + 20.0;
    // Just right of where the half disc meets the top edge, the box is full; an ellipse
    // (rx = half the width) would still be curving away there.
    assert_eq!(
        at(&r, 1.0, left + h / 2.0 + 2.0, top + 0.5),
        premul(BOX),
        "top edge"
    );
    assert_eq!(
        at(&r, 1.0, left + 1.5, top + 1.5),
        [0; 4],
        "the end is round"
    );
    assert_eq!(
        at(&r, 1.0, left + 1.5, top + h / 2.0),
        premul(BOX),
        "the end's middle"
    );
    assert_t0("pill-box", &r);
}

/// One glyph on one line: the box, the stroke and the fill each composite one mask directly.
#[test]
fn one_glyph_one_line_t0() {
    let (r, plan, shaped) = draw(&one_glyph()).unwrap();
    assert_eq!(layout(&plan).lines.len(), 1);
    assert_eq!(shaped.words[0].glyphs.len(), 1);
    let (x, y) = glyph_centre(&plan, &shaped, 0, 0, 800.0);
    assert_eq!(at(&r, 1.0, x, y), premul(FILL), "inside W");
    assert_t0("one-glyph-one-line", &r);
}

#[test]
fn no_nan_premultiplied() {
    let (mut plan, shaped, fonts) = prepare(&generated(true, true, true, 1.0)).unwrap();
    plan.paint.color = [f64::NAN, 2.0, -1.0, 0.5];
    plan.paint.stroke = Some(PaintStroke {
        color: [f64::INFINITY, 0.5, 0.5, f64::NAN],
        width: f64::NAN,
    });
    plan.paint.background = Some(PaintBox {
        color: [0.5, 0.5, 0.5, 0.25],
        padding: f64::NAN,
        radius: f64::NEG_INFINITY,
    });
    plan.paint.highlight = Some([0.0, 0.0, 0.0, 0.0]);
    let r = raster(&plan, &shaped, &fonts, 1.0).unwrap();
    assert!(!r.rgba8.is_empty());
    for (i, p) in r.rgba8.as_chunks::<4>().0.iter().enumerate() {
        assert!(
            p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3],
            "pixel {i}: {p:?}"
        );
        if p[3] == 0 {
            assert_eq!(*p, [0; 4], "pixel {i}");
        }
    }
    // A non-finite or out-of-range channel is clamped (NaN → 0, 2 → 1, −1 → 0), the stroke
    // of NaN alpha and width is not drawn, and the box's NaN padding is 0: the fill
    // `[0, 0.5, 0, 0.5]` over the box `[0.125, 0.125, 0.125, 0.25]`.
    let (x, y) = glyph_centre(&plan, &shaped, 0, 0, 650.0);
    assert_eq!(at(&r, 1.0, x, y), [16, 143, 16, 159]);
    // And the same input draws the same bytes again.
    assert_eq!(raster(&plan, &shaped, &fonts, 1.0).unwrap(), r);
}

#[test]
fn cache_keeps_rasters_by_input() {
    let (plan, shaped, fonts) = prepare(&generated(true, true, false, 1.0)).unwrap();
    let mut cache = RasterCache::new(fin_captions::CACHE_BYTES);
    let a = cache.get(&plan, &shaped, &fonts, 1.0).unwrap();
    let b = cache.get(&plan, &shaped, &fonts, 1.0).unwrap();
    assert!(Arc::ptr_eq(&a, &b), "the same input is one raster");
    assert_eq!(cache.len(), 1);
    let c = cache.get(&plan, &shaped, &fonts, 2.0).unwrap();
    assert!(!Arc::ptr_eq(&a, &c), "another scale");
    let mut active = plan.clone();
    active.words[0].active = true;
    active.paint.highlight = Some(HIGHLIGHT);
    let d = cache.get(&active, &shaped, &fonts, 1.0).unwrap();
    assert_ne!(*a, *d, "another state");
    assert_eq!(cache.len(), 3);
    assert!(cache.bytes() >= a.bytes() + c.bytes() + d.bytes());
    // A budget of one raster keeps only the latest.
    let mut small = RasterCache::new(a.bytes() + 64 * 1024);
    small.get(&plan, &shaped, &fonts, 1.0).unwrap();
    small.get(&active, &shaped, &fonts, 1.0).unwrap();
    assert_eq!(small.len(), 1);
    // A mismatched plan is refused, not cached.
    let mut moved = plan.clone();
    moved.layout.as_mut().unwrap().words[0].x += 64;
    assert!(cache.get(&moved, &shaped, &fonts, 1.0).is_err());
    assert_eq!(cache.len(), 3);
    // Glyphs shaped at another weight are another input.
    let mut heavier = shaped.clone();
    for g in heavier.words.iter_mut().flat_map(|w| &mut w.glyphs) {
        g.weight = 700;
    }
    let e = cache.get(&plan, &heavier, &fonts, 1.0).unwrap();
    assert!(!Arc::ptr_eq(&a, &e), "another weight");
    assert_eq!(cache.len(), 4);
    // Non-finite values are keyed by their bits: NaN and infinity are two inputs.
    let mut nan = plan.clone();
    nan.paint.color[0] = f64::NAN;
    let mut inf = plan.clone();
    inf.paint.color[0] = f64::INFINITY;
    cache.get(&nan, &shaped, &fonts, 1.0).unwrap();
    cache.get(&inf, &shaped, &fonts, 1.0).unwrap();
    assert_eq!(cache.len(), 6);
}

/// `shape`'s `Unavailable` (the font files are not all here) is an unmeasured caption.
#[test]
fn unavailable_shape_is_unmeasured() {
    let missing = vec!["ab".repeat(32)];
    let shaped = fin_text::Shaped::Unavailable {
        missing: missing.clone(),
    };
    let e = fin_captions::shaped_text(shaped).unwrap_err();
    assert_eq!(e.code, "CAPTIONS_UNMEASURED", "{e:?}");
    assert_eq!(e.details["reason"], "fontMissing");
    assert_eq!(e.details["keys"], serde_json::json!(missing));
}

/// Every case's hash against the golden: on `wasm32-wasip1` this proves the raster equals the
/// native one. `FIN_CAPTIONS_BLESS=1` rewrites the golden (native only).
#[test]
fn wasm32_hashes_identical() {
    let mut hashes = BTreeMap::new();
    for (name, case) in cases() {
        if let Some((r, _, _)) = draw(&case) {
            hashes.insert(name.to_string(), hash(&r));
        } else if let Some(h) = golden().get(name) {
            // The real font is absent locally: keep its golden as it is.
            hashes.insert(name.to_string(), h.clone());
        }
    }
    if blessing() {
        if cfg!(target_family = "wasm") {
            panic!("bless natively");
        }
        let doc = serde_json::json!({
            "note": "BLAKE3 of fin-captions rasters (tests/raster.rs `hash`): T0 on every architecture and on wasm32-wasip1. Rewrite with FIN_CAPTIONS_BLESS=1 (native) only when RENDER_VERSION moves.",
            "hashes": hashes,
        });
        let text = serde_json::to_string_pretty(&doc).unwrap() + "\n";
        std::fs::write(GOLDEN_PATH, text).unwrap();
        return;
    }
    assert_eq!(hashes, golden(), "the rasters moved");
}

/// Two lines at 1080p (Noto Sans when the cache has it, else the test font) with stroke, box
/// and highlight: ≤ 2 ms a raster in release. Informational unless `FIN_STRICT_TIMING=1`
/// (and never in debug).
///
/// Measured 2026-11-16 on the shared 10-core Linux host under load 25–48 (swap full): release
/// median 3.2–3.4 ms (identical runs 2.9–4.7 ms), of which zeno's per-glyph stroker (round
/// joins, the plan's definition) is 1.4–1.7 ms, fills 0.2–0.3 ms, outlines 0.05 ms,
/// compositing and quantising the 826 × 180 bitmap the rest; 1.1 ms without a stroke. Accepted
/// as informational there. Task 26 (2026-11-19, the same VM at load 3.6–6.7): median
/// 2.9–3.2 ms, p95 3.9–4.2 ms, still over budget (Gitea issue 268).
#[test]
fn budget_two_lines_1080() {
    let case = if noto().is_some() {
        real_two_lines()
    } else {
        Case {
            font: Font::TestSans,
            size: 64.0,
            ..real_two_lines()
        }
    };
    let (plan, shaped, fonts) = prepare(&case).unwrap();
    assert_eq!(layout(&plan).lines.len(), 2, "two lines");
    let mut times = Vec::new();
    for _ in 0..21 {
        let t = Instant::now();
        let r = raster(&plan, &shaped, &fonts, 1.0).unwrap();
        times.push(t.elapsed().as_secs_f64() * 1000.0);
        assert!(r.size.width > 0);
    }
    times.sort_by(f64::total_cmp);
    let median = times[times.len() / 2];
    let p95 = times[(times.len() * 95).div_ceil(100) - 1];
    eprintln!(
        "budget_two_lines_1080: median {median:.3} ms, p95 {p95:.3} ms (min {:.3} ms, n {})",
        times[0],
        times.len()
    );
    let strict = std::env::var("FIN_STRICT_TIMING").is_ok_and(|v| v == "1");
    if strict && !cfg!(debug_assertions) {
        assert!(median <= 2.0, "median {median:.3} ms > 2 ms");
    }
}

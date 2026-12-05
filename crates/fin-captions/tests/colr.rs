//! Vector colour emoji in the caption raster (#203, spec 6 §11.4): a `COLR` glyph (version 1's
//! paint graph, or version 0's layers) is painted, not outlined. `TestColr` (`fin-testfonts`,
//! generated) has one of each. Hashes: `golden/colr.json`, T0 on every architecture and on
//! wasm32 (plan Decision 25); `FIN_CAPTIONS_BLESS=1` rewrites it (native only;
//! under cargo-nextest, bless with `-j 1`: the entries are merged into one file).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use fin_captions::{CaptionRaster, FontBytes, Scaled, raster, raster_with};
use fin_core::eval::{CaptionPaint, CaptionPlan, PaintBox, PaintStroke, WordPlan};
use fin_core::layout::{Align, FaceRef, Measured, TextMeasurer, TextRequest, TextStyle};
use fin_core::time::Rational;
use fin_testfonts::{COLR_V0, COLR_V1};
use fin_text::{Measurer, ShapedText};
use sha2::{Digest, Sha256};

const GOLDEN: &str = include_str!("golden/colr.json");
const GOLDEN_PATH: &str = "tests/golden/colr.json";

const FILL: [f64; 4] = [0.2, 0.8, 0.3, 1.0];

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[derive(Default)]
struct MapBytes(BTreeMap<String, Arc<[u8]>>);

impl FontBytes for MapBytes {
    fn get(&self, sha256: &str) -> Option<Arc<[u8]>> {
        self.0.get(sha256).cloned()
    }
}

fn paint(color: [f64; 4], decorated: bool) -> CaptionPaint {
    CaptionPaint {
        color,
        stroke: decorated.then_some(PaintStroke {
            color: [0.0, 0.0, 0.0, 1.0],
            width: 2.0,
        }),
        background: decorated.then_some(PaintBox {
            color: [0.1, 0.1, 0.1, 0.6],
            padding: 6.0,
            radius: 6.0,
        }),
        highlight: None,
        origin: [100.0, 200.0],
    }
}

fn draw(words: &[&str], size: f64, paint: CaptionPaint, scale: f64) -> (CaptionRaster, ShapedText) {
    try_draw(words, size, paint, scale).unwrap()
}

/// `words` in `TestColr` at `size` px, measured, shaped and drawn at `scale`.
fn try_draw(
    words: &[&str],
    size: f64,
    paint: CaptionPaint,
    scale: f64,
) -> Result<(CaptionRaster, ShapedText), fin_core::CoreError> {
    draw_in(fin_testfonts::test_colr(), words, size, paint, scale)
}

/// [`try_draw`] in the font `data`.
fn draw_in(
    data: Vec<u8>,
    words: &[&str],
    size: f64,
    paint: CaptionPaint,
    scale: f64,
) -> Result<(CaptionRaster, ShapedText), fin_core::CoreError> {
    let (plan, shaped, fonts) = setup(data, words, size, paint);
    let r = raster(&plan, &shaped, &fonts, scale)?;
    Ok((r, shaped))
}

/// `words` in the font `data` at `size` px, measured and shaped: the still plan to draw.
fn setup(
    data: Vec<u8>,
    words: &[&str],
    size: f64,
    paint: CaptionPaint,
) -> (CaptionPlan, ShapedText, MapBytes) {
    let info = fin_text::font_info(&data).unwrap().remove(0);
    let sha = sha256_hex(&data);
    let mut bytes = MapBytes::default();
    bytes.0.insert(sha.clone(), data.into());
    let face = FaceRef {
        sha256: sha,
        face: 0,
        family: info.family.clone(),
        weight: info.weight,
        italic: info.italic,
    };
    let req = TextRequest {
        words: words.iter().map(|w| w.to_string()).collect(),
        style: TextStyle {
            family: info.family,
            weight: info.weight,
            italic: false,
            size,
            line_height: 1.25,
            letter_spacing: 0.0,
            align: Align::Left,
        },
        faces: vec![face],
        max_width: None,
        max_lines: None,
    };
    let fonts = Arc::new(bytes);
    let m = Measurer::new(fonts.clone());
    let Measured::Layout(layout) = m.measure(&req).unwrap() else {
        panic!("the font is present")
    };
    let shaped = fin_captions::shaped_text(m.shape(&req).unwrap()).unwrap();
    let plan = CaptionPlan {
        words: words
            .iter()
            .enumerate()
            .map(|(i, w)| {
                let start = Rational::new(i as i64, 2).unwrap();
                let end = Rational::new(i as i64 + 1, 2).unwrap();
                WordPlan::still(w.to_string(), start, end, false)
            })
            .collect(),
        style: "default".into(),
        paint,
        layout: Some(layout),
        unmeasured: None,
    };
    drop(m);
    let fonts = Arc::try_unwrap(fonts).ok().expect("the measurer is gone");
    (plan, shaped, fonts)
}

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

/// Asserts `name`'s hash against the golden; when blessing, rewrites its entry instead.
fn assert_t0(name: &str, r: &CaptionRaster) {
    if std::env::var("FIN_CAPTIONS_BLESS").is_ok_and(|v| v == "1") {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _held = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(GOLDEN_PATH);
        let mut v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        v["hashes"][name] = hash(r).into();
        std::fs::write(path, serde_json::to_string_pretty(&v).unwrap() + "\n").unwrap();
        return;
    }
    let v: serde_json::Value = serde_json::from_str(GOLDEN).unwrap();
    let want = v["hashes"][name]
        .as_str()
        .unwrap_or_else(|| panic!("{name}: no golden (bless with FIN_CAPTIONS_BLESS=1)"));
    assert_eq!(hash(r), want, "{name}: the raster moved");
}

fn q(v: f64) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// The pixel `(x, y)` of the raster.
fn px(r: &CaptionRaster, x: u32, y: u32) -> [u8; 4] {
    let i = (y as usize * r.size.width as usize + x as usize) * 4;
    r.rgba8[i..i + 4].try_into().unwrap()
}

#[test]
fn test_colr_font_has_both_formats() {
    use skrifa::MetadataProvider;
    use skrifa::color::ColorGlyphFormat;
    let font = fin_testfonts::test_colr();
    let f = skrifa::FontRef::new(&font).unwrap();
    let glyphs = f.color_glyphs();
    let id = |c| skrifa::GlyphId::new(u32::from(fin_testfonts::colr_glyph_id(c)));
    let v1 = glyphs.get(id(COLR_V1)).map(|g| g.format());
    assert!(matches!(v1, Some(ColorGlyphFormat::ColrV1)));
    let v0 = glyphs.get(id(COLR_V0)).map(|g| g.format());
    assert!(matches!(v0, Some(ColorGlyphFormat::ColrV0)));
    assert!(glyphs.get(id('a')).is_none());
}

/// Version 0: the square's layer in palette orange, the circle's in the foreground (the word's
/// fill); neither is the glyph's own rectangle outline in the fill colour.
#[test]
fn colr_v0_layers_are_painted() {
    // At 100 px an em is 100 px: the square (100…900 × 0…800 units) is the 80 × 80 picture,
    // narrower than the glyph's own rectangle outline (50…950): that is not drawn.
    let (r, _) = draw(&["\u{1F601}"], 100.0, paint(FILL, false), 1.0);
    // (The baseline falls between pixels: one more row covers the square's fractional edges.)
    assert_eq!(r.size.width, 80);
    assert!((80..=81).contains(&r.size.height), "{}", r.size.height);
    // The square's corner, outside the circle: orange, opaque.
    assert_eq!(px(&r, 2, 2), [255, 102, 0, 255]);
    // The circle's centre (500, 400): the foreground colour.
    assert_eq!(px(&r, 40, 40), [q(FILL[0]), q(FILL[1]), q(FILL[2]), 255]);
    // The foreground follows the word's colour.
    let (r2, _) = draw(
        &["\u{1F601}"],
        100.0,
        paint([1.0, 0.0, 0.0, 1.0], false),
        1.0,
    );
    assert_eq!(px(&r2, 40, 40), [255, 0, 0, 255]);
    assert_eq!(px(&r2, 2, 2), [255, 102, 0, 255]);
    assert_t0("colr-v0-100", &r);
}

/// Version 1: the radial gradient, the multiplied circle, the rotated sweep and the translated
/// half-transparent circle, inside the clip box.
#[test]
fn colr_v1_paint_graph_is_painted() {
    // The fills' union is the square (100…900 × 0…800 units, every other layer inside it):
    // 80 × 80 px (81 with the fractional baseline).
    let (r, _) = draw(&["\u{1F600}"], 100.0, paint(FILL, false), 1.0);
    assert_eq!(r.size.width, 80);
    assert!((80..=81).contains(&r.size.height), "{}", r.size.height);
    // Near the square's corner the radial gradient (r 500 about (500, 400)) is past its end:
    // padded orange, opaque.
    assert_eq!(px(&r, 1, 1), [255, 102, 0, 255]);
    // The circle's left part (320, 350), outside the triangle: dark brown multiplied over the
    // gradient: dark.
    let dark = px(&r, 22, 45);
    assert!(dark[3] == 255 && dark[0] < 80, "{dark:?}");
    // The rotated triangle near its apex, where the sweep pads its first stop: yellow.
    assert_eq!(px(&r, 35, 28), [255, 204, 0, 255]);
    // Every pixel is premultiplied (colour never above alpha).
    assert!(
        r.rgba8
            .chunks(4)
            .all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3])
    );
    assert_t0("colr-v1-100", &r);
}

/// Text and both emoji with a stroke and a background, and at a fractional scale: the T0
/// goldens on every architecture and on wasm32.
#[test]
fn colr_mixed_goldens() {
    let (r, _) = draw(&["ab\u{1F600}", "c\u{1F601}"], 48.0, paint(FILL, true), 1.0);
    assert_t0("colr-mixed-48", &r);
    let (r, _) = draw(&["\u{1F600}\u{1F601}"], 33.0, paint(FILL, false), 1.37);
    assert_t0("colr-scaled-33x1.37", &r);
}

/// A colour glyph's image is planned like every mask: one past the raster limit is refused
/// with `MEDIA_LIMIT` before it is painted.
#[test]
fn colr_planned_before_painting() {
    let e = try_draw(&["\u{1F600}"], 1000.0, paint(FILL, false), 16.0).unwrap_err();
    assert_eq!(e.code, "MEDIA_LIMIT", "{e:?}");
    assert_eq!(e.details["limit"], "captionRaster");
}

/// Golden gaps (#203 review): a padded linear gradient to the foreground colour and a repeated
/// radial gradient (`COLR_LINES`), interpolated in linear light.
#[test]
fn colr_linear_and_repeated_radial() {
    let (r, _) = draw(&["\u{1F602}"], 100.0, paint(FILL, false), 1.0);
    assert_eq!(r.size.width, 80);
    // The square's left edge is the first stop (yellow), its right edge the foreground (each
    // pixel centre half a pixel into the gradient).
    let near = |a: [u8; 4], b: [u8; 4]| a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 6);
    let left = px(&r, 0, 2);
    assert!(near(left, [255, 204, 0, 255]), "{left:?}");
    let right = px(&r, 79, 2);
    assert!(
        near(right, [q(FILL[0]), q(FILL[1]), q(FILL[2]), 255]),
        "{right:?}"
    );
    // Midway, linear light: brighter than the sRGB average of the ends would be.
    let mid = px(&r, 40, 2);
    let srgb_mean = (255 + q(FILL[0]) as u32) / 2;
    assert!(u32::from(mid[0]) > srgb_mean, "{mid:?} vs {srgb_mean}");
    // The radial's stops span 0…0.5 of its 0…100-unit radii, so it repeats every 5 px out from
    // the circle's centre (40, 40): a pixel 0.7 px out and one 5.5 px out nearly match, and
    // differ from one 2.5 px out (mid-line).
    let (a, b, mid) = (px(&r, 40, 40), px(&r, 45, 40), px(&r, 42, 40));
    assert!(near(a, b), "{a:?} {b:?}");
    assert!(!near(a, mid), "{a:?} {mid:?}");
    assert_t0("colr-lines-100", &r);
}

/// The hostile fonts (#203 review B1, B2, S2, S7–S9) finish at once and draw what the spec says.
#[test]
fn hostile_colr_fonts() {
    use fin_testfonts::{Hostile, test_colr_hostile};
    let one = |h: Hostile| {
        let t = std::time::Instant::now();
        let r = draw_in(
            test_colr_hostile(h),
            &["\u{1F600}"],
            100.0,
            paint(FILL, false),
            1.0,
        )
        .unwrap()
        .0;
        assert!(
            t.elapsed() < std::time::Duration::from_secs(5),
            "{h:?}: {:?}",
            t.elapsed()
        );
        r
    };
    // Refused: a cycle, a fan-out of 10⁸ fills, 2⁴⁰ nested composites: nothing is drawn.
    for h in [
        Hostile::Cycle,
        Hostile::LayerFanOut,
        Hostile::NestedComposite,
    ] {
        let r = one(h);
        assert_eq!((r.size.width, r.size.height), (0, 0), "{h:?}");
    }
    // A ×30000 transform inside a small clip box: refused (a clip far past the image), never
    // a gigapixel mask.
    let r = one(Hostile::HugeTransform);
    assert_eq!((r.size.width, r.size.height), (0, 0));
    // No CPAL: the COLR is ignored and the glyph's own rectangle outline drawn in the fill.
    let r = one(Hostile::NoCpal);
    assert_eq!(r.size.width, 90);
    assert_eq!(px(&r, 45, 40), [q(FILL[0]), q(FILL[1]), q(FILL[2]), 255]);
    // A degenerate linear gradient draws nothing: the circle shows the square's orange.
    let r = one(Hostile::DegenerateLinear);
    assert_eq!(px(&r, 40, 40), [255, 102, 0, 255]);
    // A solid colour under a singular transform still fills its clip.
    let r = one(Hostile::SingularSolid);
    assert_eq!(r.size.width, 80);
    assert_eq!(px(&r, 40, 40), [255, 204, 0, 255]);
    assert_t0("colr-hostile-degenerate", &one(Hostile::DegenerateLinear));
    // A layer list whose last index is past every index (it wraps on wasm32): the glyph is
    // refused, not drawn as the square alone.
    let r = one(Hostile::LayerOverflow);
    assert_eq!((r.size.width, r.size.height), (0, 0));
}

/// Review BL1: 9,750 sweep fills (under the operation budget), at 1000 px and ten in a word at
/// 300 px: the bounds pass reckons their pixel work past the caption's budget (`MAX_WORK`), so
/// nothing is painted and the caption is quick; one glyph at a small size fits and is painted.
#[test]
fn colr_pixel_work_is_budgeted_per_caption() {
    use fin_testfonts::{Hostile, test_colr_hostile};
    let t = std::time::Instant::now();
    let word = "\u{1F600}".repeat(10);
    for (words, size) in [(["\u{1F600}"], 1000.0), ([word.as_str()], 300.0)] {
        let r = draw_in(
            test_colr_hostile(Hostile::SweepWork),
            &words,
            size,
            paint(FILL, false),
            1.0,
        )
        .unwrap()
        .0;
        assert_eq!((r.size.width, r.size.height), (0, 0), "{size}");
    }
    // Nothing is painted, so this is bounds walks alone: one for the at-rest decision (an
    // identical glyph is reckoned once there) and one per glyph as its word is placed, each
    // under the operation budget: well under 2 s even unoptimised on a loaded runner.
    assert!(
        t.elapsed() < std::time::Duration::from_secs(2),
        "{:?}",
        t.elapsed()
    );
    // 9,750 fills of a 9 × 9 box: within the budget, painted.
    let r = draw_in(
        test_colr_hostile(Hostile::SweepWork),
        &["\u{1F600}"],
        10.0,
        paint(FILL, false),
        1.0,
    )
    .unwrap()
    .0;
    assert!(r.size.width > 0);
}

/// Which of `plan`'s words `r` shows a colour glyph for: a quad's bitmap with ink, or ink in the
/// block's column through the word box's centre (one line, left-aligned, from the paint's
/// origin; `scale` output px per frame px).
fn drawn_words(r: &CaptionRaster, plan: &CaptionPlan, scale: f64) -> Vec<bool> {
    let layout = plan.layout.as_ref().unwrap();
    (0..plan.words.len())
        .map(|i| {
            if let Some(q) = r.quads.iter().find(|q| q.word == i) {
                return q.rgba8.chunks(4).any(|p| p[3] > 0);
            }
            let b = &layout.words[i];
            let x = plan.paint.origin[0] + (f64::from(b.x) + f64::from(b.width) / 2.0) / 64.0;
            let col = ((x - r.origin[0]) * scale).floor();
            (col >= 0.0 && col < f64::from(r.size.width))
                && (0..r.size.height).any(|y| px(r, col as u32, y)[3] > 0)
        })
        .collect()
}

/// Review SF1, SF2: twelve one-emoji words, each within the caption's budget but not all:
/// exactly the first ten may draw, at every frame of an animation, whether a word is grown (as
/// a quad or inline), highlighted or faded out. Words 0–8 are faded out in every frame: they
/// still take their share (what draws is decided at rest, every word counted), so word 9 draws
/// and word 10 never does, not even as a quad (the block's words and the quads share the
/// budget); and only one glyph is painted, which keeps the test quick. A glyph whose quad would
/// pass the painter's scratch limit draws in no frame.
#[test]
fn colr_budget_is_shared_and_holds_across_frames() {
    use fin_testfonts::{Work, test_colr_work};
    let words = ["\u{1F600}"; 12];
    let (mut plan, shaped, fonts) = setup(
        test_colr_work(Work::Solid, 60),
        &words,
        400.0,
        paint(FILL, false),
    );
    for w in &mut plan.words[..9] {
        w.opacity = 0.0;
    }
    let still = plan.words.clone();
    let mut quads = 0;
    // (word, scale, opacity, active, modes): at rest; word 9 grown (as a quad and inline);
    // word 10 grown and highlighted; word 9 faded out.
    let both: &[Scaled] = &[Scaled::Quads, Scaled::Inline];
    for (w, scale, opacity, active, modes) in [
        (9, 1.0, 1.0, false, &[Scaled::Quads][..]),
        (9, 1.1, 1.0, true, both),
        (10, 1.1, 1.0, true, &[Scaled::Quads][..]),
        (9, 1.0, 0.0, false, &[Scaled::Quads][..]),
    ] {
        plan.words = still.clone();
        plan.words[w].scale = scale;
        plan.words[w].opacity = opacity;
        plan.words[w].active = active;
        let want: Vec<bool> = (0..12).map(|i| i == 9 && opacity > 0.0).collect();
        for &scaled in modes {
            let r = raster_with(&plan, &shaped, &fonts, 1.0, scaled).unwrap();
            let got = drawn_words(&r, &plan, 1.0);
            assert_eq!(got, want, "word {w} ×{scale} α{opacity} {scaled:?}");
            quads += r.quads.len();
        }
    }
    // Word 9 grown was a quad (its neighbours faded or undrawn: room); word 10's quad would
    // draw nothing, so there is none.
    assert_eq!(quads, 1);
    // Far within the work budget but past the scratch limit as a quad (2×: 1,800² px, about
    // 25 B a pixel for its base, output and clip): not drawn at rest, nor grown, as a quad or
    // inline. At 800 px its quad fits, and it draws in every frame.
    for (size, drawn) in [(1000.0, false), (800.0, true)] {
        let (mut plan, shaped, fonts) = setup(
            test_colr_work(Work::Solid, 1),
            &["\u{1F600}"],
            size,
            paint(FILL, false),
        );
        for (scale, scaled) in [
            (1.0, Scaled::Quads),
            (1.1, Scaled::Quads),
            (1.1, Scaled::Inline),
        ] {
            plan.words[0].scale = scale;
            let r = raster_with(&plan, &shaped, &fonts, 1.0, scaled).unwrap();
            assert_eq!(
                drawn_words(&r, &plan, 1.0),
                [drawn],
                "{size} ×{scale} {scaled:?}"
            );
            let quad = scale != 1.0 && scaled == Scaled::Quads && drawn;
            assert_eq!(
                r.quads.len(),
                usize::from(quad),
                "{size} ×{scale} {scaled:?}"
            );
        }
    }
}

/// Review SF2: one word of ten 9,750-fill glyphs at 10 px, each within the budget but not the
/// ten: the first N are painted, the ink ending at the Nth glyph (block and quads sharing the
/// budget: `colr_budget_is_shared_and_holds_across_frames`).
#[test]
fn colr_budget_is_shared_within_a_word() {
    use fin_testfonts::{Hostile, test_colr_hostile};
    let word = "\u{1F600}".repeat(10);
    let (plan, shaped, fonts) = setup(
        test_colr_hostile(Hostile::SweepWork),
        &[word.as_str()],
        10.0,
        paint(FILL, false),
    );
    let ink = |r: &CaptionRaster| {
        let w = r.size.width;
        let cols: Vec<u32> = (0..w)
            .filter(|&x| (0..r.size.height).any(|y| px(r, x, y)[3] > 0))
            .collect();
        (cols.first().copied(), cols.last().map(|l| l + 1))
    };
    let advance = f64::from(plan.layout.as_ref().unwrap().words[0].width) / 64.0 / 10.0;
    let r = raster(&plan, &shaped, &fonts, 1.0).unwrap();
    let (Some(l), Some(right)) = ink(&r) else {
        panic!("nothing drawn")
    };
    let n = (f64::from(right - l) / advance).ceil() as usize;
    // Each reckons between a sixth and a fifth of the budget (9,750 sweep fills of its box,
    // padded a pixel a side, weight 10): five fit.
    assert_eq!(n, 5);
    // The ink starts at the word's first glyph and ends inside its Nth.
    let start = plan.paint.origin[0] - r.origin[0];
    assert!(
        f64::from(l) < start + advance,
        "ink from {l}, the word from {start}"
    );
    assert!(f64::from(right) <= start + n as f64 * advance + 1.0);
}

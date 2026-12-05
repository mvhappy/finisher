//! Bitmap colour emoji in the caption raster (6D Task 21, spec §11.4): a CBDT strike's PNG,
//! scaled by area (down) or linearly (up) to the glyph's size, premultiplied, drawn in the word's
//! fill pass. `TestEmoji` (`fin-testfonts`) carries one strike whose PNG the test supplies, so
//! a malformed strike is a font built with garbage. The `real-*` cases draw the catalog's Noto
//! Color Emoji from the cache `FIN_FONT_CACHE` (skipped with a notice when it is absent; a
//! failure under `FIN_REQUIRE_FONTS=1`). Hashes: `golden/emoji.json`, T0 on every architecture
//! and on wasm32 (plan Decision 25); `FIN_CAPTIONS_BLESS=1` rewrites it (native only;
//! under cargo-nextest, bless with `-j 1`: the entries are merged into one file).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use fin_captions::{CaptionRaster, FontBytes, raster};
use fin_core::eval::{CaptionPaint, CaptionPlan, PaintBox, PaintStroke, WordPlan};
use fin_core::layout::{Align, FaceRef, Measured, TextMeasurer, TextRequest, TextStyle};
use fin_core::time::Rational;
use fin_testfonts::{EMOJI, EmojiStrike};
use fin_text::{Measurer, ShapedText};
use sha2::{Digest, Sha256};

const GOLDEN: &str = include_str!("golden/emoji.json");
const GOLDEN_PATH: &str = "tests/golden/emoji.json";

/// Noto Sans Regular and Noto Color Emoji (the CBDT build), as the font catalog pins them.
const NOTO_SANS: &str = "f3961a9cde016d41a4879aecda1474d3a36d6bf54fa0e4643de029cc2248b0e8";
const NOTO_EMOJI: &str = "15671215ab769fdc7162a045d56fd7d7e477c51b04e6b3c761d914d8fdd6cc44";

const FILL: [f64; 4] = [1.0, 0.9, 0.2, 1.0];
const STROKE: [f64; 4] = [0.0, 0.0, 0.0, 1.0];
const BOX: [f64; 4] = [0.1, 0.1, 0.1, 0.6];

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

fn required() -> bool {
    std::env::var("FIN_REQUIRE_FONTS").is_ok_and(|v| v == "1")
}

/// A catalog font from the warmed cache, or `None` (a failure under `FIN_REQUIRE_FONTS=1`).
fn cached(sha: &str) -> Option<Vec<u8>> {
    let Some(dir) = std::env::var_os("FIN_FONT_CACHE").map(PathBuf::from) else {
        assert!(
            !required(),
            "FIN_REQUIRE_FONTS=1: FIN_FONT_CACHE is not set"
        );
        eprintln!("emoji: real fonts skipped: FIN_FONT_CACHE is not set");
        return None;
    };
    let Ok(data) = std::fs::read(dir.join(sha)) else {
        assert!(
            !required(),
            "FIN_REQUIRE_FONTS=1: {sha} is not in the cache"
        );
        eprintln!("emoji: real fonts skipped: {sha} is not in the cache");
        return None;
    };
    assert_eq!(sha256_hex(&data), sha, "the cache file's SHA-256 differs");
    Some(data)
}

// ---- PNGs ----------------------------------------------------------------------------

fn encode(w: u32, h: u32, color: png::ColorType, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, w, h);
    enc.set_color(color);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().unwrap();
    writer.write_image_data(data).unwrap();
    writer.finish().unwrap();
    out
}

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const MAGENTA: [u8; 4] = [255, 0, 255, 255];
/// Straight blue at alpha 128; premultiplied `[0, 0, 128, 128]`.
const BLUE_HALF: [u8; 4] = [0, 0, 255, 128];

/// 8×8 RGBA: four 4×4 quadrants, red, green, magenta, half-transparent blue.
fn quadrants() -> Vec<u8> {
    let mut px = Vec::new();
    for y in 0..8 {
        for x in 0..8 {
            px.extend(match (x < 4, y < 4) {
                (true, true) => RED,
                (false, true) => GREEN,
                (true, false) => MAGENTA,
                (false, false) => BLUE_HALF,
            });
        }
    }
    encode(8, 8, png::ColorType::Rgba, &px)
}

/// 8×8 opaque grey pixels in a checkerboard of 0 and 255.
fn checkerboard() -> Vec<u8> {
    let px: Vec<u8> = (0..64)
        .map(|i| if (i % 8 + i / 8) % 2 == 0 { 0 } else { 255 })
        .collect();
    encode(8, 8, png::ColorType::Grayscale, &px)
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// A PNG whose header claims `w × h` pixels (the rest is a real 1 × 1 image's, so the data is
/// far too short): CRC fixed up, so only the claim is wrong.
fn claims(w: u32, h: u32) -> Vec<u8> {
    let mut png = encode(1, 1, png::ColorType::Grayscale, &[0]);
    png[16..20].copy_from_slice(&w.to_be_bytes());
    png[20..24].copy_from_slice(&h.to_be_bytes());
    let crc = crc32(&png[12..29]);
    png[29..33].copy_from_slice(&crc.to_be_bytes());
    png
}

/// The 8×8 strike at 8 ppem: the bitmap spans one em wide and rises 7 px above the baseline.
const STRIKE: EmojiStrike = EmojiStrike {
    ppem_x: 8,
    ppem_y: 8,
    width: 8,
    height: 8,
    bearing_x: 0,
    bearing_y: 7,
};

// ---- Drawing -------------------------------------------------------------------------

struct Case {
    faces: Vec<Vec<u8>>,
    words: Vec<&'static str>,
    active: Option<usize>,
    size: f64,
    paint: CaptionPaint,
    scale: f64,
}

fn paint(stroke: bool, background: bool) -> CaptionPaint {
    CaptionPaint {
        color: FILL,
        stroke: stroke.then_some(PaintStroke {
            color: STROKE,
            width: 2.0,
        }),
        background: background.then_some(PaintBox {
            color: BOX,
            padding: 6.0,
            radius: 6.0,
        }),
        highlight: None,
        origin: [100.0, 200.0],
    }
}

fn case(font: Vec<u8>, word: &'static str, size: f64) -> Case {
    Case {
        faces: vec![font],
        words: vec![word],
        active: None,
        size,
        paint: paint(false, false),
        scale: 1.0,
    }
}

/// Measures and shapes `case` with its faces (the first is the style's), and draws it.
fn prepare(case: &Case) -> (CaptionPlan, ShapedText, MapBytes) {
    let mut bytes = MapBytes::default();
    let mut faces = Vec::new();
    for data in &case.faces {
        let info = fin_text::font_info(data).unwrap().remove(0);
        let sha = sha256_hex(data);
        bytes.0.insert(sha.clone(), data.clone().into());
        faces.push(FaceRef {
            sha256: sha,
            face: 0,
            family: info.family,
            weight: info.weight,
            italic: info.italic,
        });
    }
    let req = TextRequest {
        words: case.words.iter().map(|w| w.to_string()).collect(),
        style: TextStyle {
            family: faces[0].family.clone(),
            weight: faces[0].weight,
            italic: false,
            size: case.size,
            line_height: 1.25,
            letter_spacing: 0.0,
            align: Align::Left,
        },
        faces,
        max_width: None,
        max_lines: None,
    };
    let fonts = Arc::new(bytes);
    let m = Measurer::new(fonts.clone());
    let Measured::Layout(layout) = m.measure(&req).unwrap() else {
        panic!("the fonts are present")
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
    let fonts = Arc::try_unwrap(fonts).ok().expect("the measurer is gone");
    (plan, shaped, fonts)
}

fn draw(case: &Case) -> (CaptionRaster, CaptionPlan, ShapedText) {
    let (plan, shaped, fonts) = prepare(case);
    let r = raster(&plan, &shaped, &fonts, case.scale).unwrap();
    (r, plan, shaped)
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

fn blessing() -> bool {
    std::env::var("FIN_CAPTIONS_BLESS").is_ok_and(|v| v == "1")
}

/// Asserts `name`'s hash against the golden; when blessing, rewrites its entry instead.
fn assert_t0(name: &str, r: &CaptionRaster) {
    if blessing() {
        // Tests run in parallel: read, merge and write the file under one lock.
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

fn premul(c: [f64; 4]) -> [u8; 4] {
    [q(c[0] * c[3]), q(c[1] * c[3]), q(c[2] * c[3]), q(c[3])]
}

/// The pixel `(x, y)` px from the bitmap's top-left corner, transparent outside it.
fn px(r: &CaptionRaster, x: u32, y: u32) -> [u8; 4] {
    if x >= r.size.width || y >= r.size.height {
        return [0; 4];
    }
    let i = (y as usize * r.size.width as usize + x as usize) * 4;
    r.rgba8[i..i + 4].try_into().unwrap()
}

fn emoji_word() -> &'static str {
    "\u{1F600}"
}

// ---- Tests ---------------------------------------------------------------------------

#[test]
fn test_emoji_font_has_a_cbdt_strike() {
    let font = fin_testfonts::test_emoji(&quadrants(), STRIKE);
    let f = swash::FontRef::from_index(&font, 0).expect("swash reads the font");
    assert!(f.table(swash::tag_from_bytes(b"CBLC")).is_some());
    assert!(f.table(swash::tag_from_bytes(b"CBDT")).is_some());
    assert_eq!(f.charmap().map(EMOJI), fin_testfonts::emoji_glyph_id());
}

/// A 32 px emoji from an 8 ppem strike is drawn ×4: each 4×4 quadrant becomes 16×16, the
/// colours exact, the half-transparent blue premultiplied, and the glyph's own rectangle
/// outline (the font has one) not drawn: the bitmap replaces it.
#[test]
fn cbdt_glyph_drawn_scaled() {
    let font = fin_testfonts::test_emoji(&quadrants(), STRIKE);
    let (r, _, shaped) = draw(&case(font, emoji_word(), 32.0));
    assert_eq!((r.size.width, r.size.height), (32, 32), "8 px × 4");
    assert_eq!(px(&r, 8, 8), RED);
    assert_eq!(px(&r, 24, 8), GREEN);
    assert_eq!(px(&r, 8, 24), MAGENTA);
    assert_eq!(px(&r, 24, 24), [0, 0, 128, 128], "premultiplied");
    // Placed at the pen, bearing_y 7 px × 4 above the baseline.
    let g = &shaped.words[0].glyphs[0];
    let baseline = 200.0 + f64::from(g.y);
    assert!(
        (r.origin[1] - (baseline - 28.0)).abs() <= 0.5,
        "{} vs {}",
        r.origin[1],
        baseline - 28.0
    );
    assert!((r.origin[0] - (100.0 + f64::from(g.x))).abs() <= 0.5);
    // Every pixel is bitmap: none is the fill colour.
    assert!(r.rgba8.chunks(4).all(|p| p != premul(FILL)));
}

/// Scaling down averages the covered source pixels (the box filter, in premultiplied space): a
/// black and white checkerboard at half size is a flat mid grey.
#[test]
fn cbdt_glyph_downscaled_is_a_box_average() {
    let font = fin_testfonts::test_emoji(&checkerboard(), STRIKE);
    let (r, _, _) = draw(&case(font, emoji_word(), 4.0));
    assert_eq!((r.size.width, r.size.height), (4, 4));
    assert!(
        r.rgba8.chunks(4).all(|p| p == [128, 128, 128, 255]),
        "{:?}",
        &r.rgba8[..16]
    );
}

/// The output scale multiplies the glyph's size: 16 px at scale 2 is the 32 px glyph's pixels.
#[test]
fn emoji_follows_the_output_scale() {
    let font = fin_testfonts::test_emoji(&quadrants(), STRIKE);
    let mut c = case(font.clone(), emoji_word(), 16.0);
    c.scale = 2.0;
    let (scaled, _, _) = draw(&c);
    let (direct, _, _) = draw(&case(font, emoji_word(), 32.0));
    assert_eq!(scaled.size, direct.size);
    assert_eq!(scaled.rgba8, direct.rgba8);
}

/// Text and emoji in one block, with a stroke and a box: the text is filled, the stroke and
/// box are drawn under, the emoji's own colours stay.
#[test]
fn emoji_mixed_with_text_t0() {
    let font = fin_testfonts::test_emoji(&quadrants(), STRIKE);
    let mut c = case(font, "ab\u{1F600}", 32.0);
    c.paint = paint(true, true);
    let (r, plan, shaped) = draw(&c);
    let glyphs = &shaped.words[0].glyphs;
    assert_eq!(glyphs.len(), 3);
    assert_eq!(glyphs[2].id, fin_testfonts::emoji_glyph_id());
    let origin = plan.paint.origin;
    // The emoji's quadrant centres, in bitmap px.
    let ex = (origin[0] + f64::from(glyphs[2].x) - r.origin[0]).round() as u32;
    let ey = (origin[1] + f64::from(glyphs[2].y) - 28.0 - r.origin[1]).round() as u32;
    assert_eq!(px(&r, ex + 8, ey + 8), RED);
    assert_eq!(px(&r, ex + 8, ey + 24), MAGENTA);
    // 'a': a 32 px TestEmoji rectangle, 50…450 units wide, 0…700 high (inside the stroke).
    let ax = (origin[0] + f64::from(glyphs[0].x) - r.origin[0] + 8.0).round() as u32;
    let ay = (origin[1] + f64::from(glyphs[0].y) - r.origin[1] - 11.0).round() as u32;
    assert_eq!(px(&r, ax, ay), premul(FILL), "the fill of 'a'");
    assert_t0("emoji-mixed", &r);
}

/// An emoji word whose fill is invisible draws no emoji (the fill pass is skipped).
#[test]
fn emoji_follows_its_words_visibility() {
    let font = fin_testfonts::test_emoji(&quadrants(), STRIKE);
    let mut c = case(font, emoji_word(), 32.0);
    c.paint.color = [1.0, 1.0, 1.0, 0.0];
    let (r, _, _) = draw(&c);
    assert_eq!((r.size.width, r.size.height), (0, 0));
}

/// A colour font with no bitmap strikes (COLR only, here an empty COLR over `TestSans`'s
/// outlines) is drawn from its outlines: the glyph's own where it has one, `.notdef` for what
/// it lacks. Documented behaviour: no painter for COLR layers yet (spec §11.4), no panic.
#[test]
fn colr_only_font_falls_back_to_outline_or_notdef() {
    let (r, plan, shaped) = draw(&case(fin_testfonts::test_color(), "a\u{1F600}", 32.0));
    let glyphs = &shaped.words[0].glyphs;
    assert_ne!(glyphs[0].id, 0, "'a' is mapped");
    assert_eq!(glyphs[1].id, 0, "the emoji is not: .notdef");
    let origin = plan.paint.origin;
    let at = |g: usize, units: f64| {
        let x = origin[0] + f64::from(glyphs[g].x) + units * 0.032 - r.origin[0];
        let y = origin[1] + f64::from(glyphs[g].y) - 11.0 - r.origin[1];
        px(&r, x.round() as u32, y.round() as u32)
    };
    assert_eq!(at(0, 250.0), premul(FILL), "'a' from its outline");
    assert_eq!(at(1, 250.0), premul(FILL), ".notdef's box");
}

/// A strike that cannot be used draws nothing (the glyph is skipped; the rest of the caption
/// is drawn): garbage, a PNG cut short, a header claiming gigapixels, and a real image past
/// the source limit.
#[test]
fn malformed_strike_is_skipped() {
    let good = quadrants();
    let big = encode(600, 600, png::ColorType::Grayscale, &vec![7u8; 600 * 600]);
    let bad: [(&str, Vec<u8>); 5] = [
        ("garbage", b"not a png at all".to_vec()),
        ("empty", Vec::new()),
        ("truncated", good[..good.len() * 2 / 3].to_vec()),
        ("claims 100000²", claims(100_000, 100_000)),
        ("past the source limit", big),
    ];
    for (name, png) in bad {
        let font = fin_testfonts::test_emoji(&png, STRIKE);
        let (r, _, _) = draw(&case(font.clone(), emoji_word(), 32.0));
        assert_eq!(
            (r.size.width, r.size.height),
            (0, 0),
            "{name}: nothing drawn"
        );
        // The text around it still draws.
        let (r, _, _) = draw(&case(font, "a\u{1F600}b", 32.0));
        assert!(r.size.width > 0 && r.size.width < 64, "{name}: only 'ab'");
    }
}

/// An emoji's size is planned like every mask: a glyph that scales past the raster limit is
/// refused with `MEDIA_LIMIT` before its bitmap is decoded or resampled.
#[test]
fn emoji_planned_before_drawing() {
    let font = fin_testfonts::test_emoji(&quadrants(), STRIKE);
    let mut c = case(font, emoji_word(), 1000.0);
    c.scale = 16.0;
    let (plan, shaped, fonts) = prepare(&c);
    let e = raster(&plan, &shaped, &fonts, 16.0).unwrap_err();
    assert_eq!(e.code, "MEDIA_LIMIT", "{e:?}");
    assert_eq!(e.details["limit"], "captionRaster");
}

/// 16-bit RGBA and 8-bit grey-alpha PNGs decode too (the real fonts use 8-bit RGBA; palette
/// and low-bit grey are `indexed_with_trns_decodes` and `low_bit_grey_with_trns_decodes`): a
/// grey-alpha pixel is premultiplied like an RGBA one.
#[test]
fn png_colour_types_decode() {
    let mut px16 = Vec::new();
    for _ in 0..64 {
        px16.extend([255u8, 255, 0, 0, 0, 0, 0x80, 0x00]);
    }
    let rgba16 = {
        let mut out = Vec::new();
        let mut enc = png::Encoder::new(&mut out, 8, 8);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Sixteen);
        let mut w = enc.write_header().unwrap();
        w.write_image_data(&px16).unwrap();
        w.finish().unwrap();
        out
    };
    let grey_alpha = encode(8, 8, png::ColorType::GrayscaleAlpha, &[200, 128].repeat(64));
    for (name, png, want) in [
        ("rgba16", rgba16, [128, 0, 0, 128]),
        ("grey-alpha", grey_alpha, [100, 100, 100, 128]),
    ] {
        let font = fin_testfonts::test_emoji(&png, STRIKE);
        let (r, _, _) = draw(&case(font, emoji_word(), 8.0));
        assert_eq!((r.size.width, r.size.height), (8, 8), "{name}");
        assert_eq!(px(&r, 3, 3), want, "{name}");
    }
}

// ---- The scaling filter (spec §5.1's box mip chain) ----------------------------------

fn strike(ppem_x: u8, ppem_y: u8, width: u8, height: u8) -> EmojiStrike {
    EmojiStrike {
        ppem_x,
        ppem_y,
        width,
        height,
        bearing_x: 0,
        bearing_y: height as i8 - 1,
    }
}

fn draw_png(png: &[u8], strike: EmojiStrike, size: f64) -> CaptionRaster {
    let font = fin_testfonts::test_emoji(png, strike);
    draw(&case(font, emoji_word(), size)).0
}

/// 4×4 opaque grey: every row `[0, 255, 0, 0]` (`by_row`: every column).
fn stripes(by_row: bool) -> Vec<u8> {
    let v = [0u8, 255, 0, 0];
    let px: Vec<u8> = (0..16)
        .map(|i| if by_row { v[i % 4] } else { v[i / 4] })
        .collect();
    encode(4, 4, png::ColorType::Grayscale, &px)
}

/// 4 → 3 px is the ratio 0.75: level `L = log2(4/3) = 0.41504`, so each pixel is the bilinear
/// sample of level 0 and of level 1 (2×2 box averages, `[127.5, 0]`), mixed by the fraction
/// 0.41504. By hand, for the pixels' centres at `u = 1/6, 1/2, 5/6`:
///   level 0 at x = 0.1667, 1.5, 2.8333:   42.5, 127.5, 0
///   level 1 at x = −0.1667, 0.5, 1.1667: 127.5,  63.75, 0   (edge-clamped)
///   mixed: 42.5 + 85·t = 77.78 → 78; 127.5 − 63.75·t = 101.04 → 101; 0.
/// (Integrating the footprint directly, as the first version did, gives 64 for the first.)
#[test]
fn downscale_is_the_box_mip_chain_at_non_power_of_two_ratios() {
    for by_row in [true, false] {
        let r = draw_png(&stripes(by_row), strike(4, 4, 4, 4), 3.0);
        assert_eq!((r.size.width, r.size.height), (3, 3));
        for y in 0..3u32 {
            for x in 0..3u32 {
                let want = [78u8, 101, 0][(if by_row { x } else { y }) as usize];
                assert_eq!(px(&r, x, y), [want, want, want, 255], "({x}, {y}) {by_row}");
            }
        }
    }
}

/// Past the level the chain has (a 1×1 last level), more shrinking reads that last level: a
/// 4×4 checkerboard drawn at 1 px is the mean of all of it.
#[test]
fn downscale_to_one_pixel_is_the_mean() {
    let px: Vec<u8> = (0..16)
        .map(|i| if (i % 4 + i / 4) % 2 == 0 { 0 } else { 200 })
        .collect();
    let png = encode(4, 4, png::ColorType::Grayscale, &px);
    let r = draw_png(&png, strike(4, 4, 4, 4), 1.0);
    assert_eq!((r.size.width, r.size.height), (1, 1));
    assert_eq!(px_of(&r), [100, 100, 100, 255]);
}

fn px_of(r: &CaptionRaster) -> [u8; 4] {
    px(r, 0, 0)
}

// ---- Strikes ---------------------------------------------------------------------------

/// A strike's `ppem_x` and `ppem_y` scale its bitmap separately: 16 × 8 px at ppem 16 × 8 is a
/// whole em wide and tall, so size 8 draws it 8 × 8 (not 16 × 8), and its bearings scale by
/// their own axis too.
#[test]
fn strike_ppem_x_and_y_scale_separately() {
    let mut data = Vec::new();
    for _ in 0..8 {
        data.extend([RED; 8].concat());
        data.extend([GREEN; 8].concat());
    }
    let png = encode(16, 8, png::ColorType::Rgba, &data);
    let mut s = strike(16, 8, 16, 8);
    s.bearing_x = 8;
    s.bearing_y = 6;
    let r = draw_png(&png, s, 8.0);
    assert_eq!(
        (r.size.width, r.size.height),
        (8, 8),
        "16 px at 16 ppem, 8 px at 8"
    );
    assert_eq!(px(&r, 1, 4), RED);
    assert_eq!(px(&r, 6, 4), GREEN);
    // Size 16: ×1 across, ×2 down.
    let r16 = draw_png(&png, s, 16.0);
    assert_eq!((r16.size.width, r16.size.height), (16, 16));
    // The bearings: 8 strike px across at ppem_x 16 is 4 px at size 8; 6 up at ppem_y 8 is 6.
    let flat = draw_png(&png, strike(16, 8, 16, 8), 8.0);
    assert_eq!(flat.origin[0] + 4.0, r.origin[0]);
    // 6 up instead of 7 (the default `height − 1`): one px lower.
    assert_eq!(r.origin[1] - flat.origin[1], 1.0);
}

/// Nonzero and negative left bearings move the bitmap by the bearing × size / ppem_x.
#[test]
fn horizontal_bearings_place_the_bitmap() {
    let at = |bx: i8| {
        let mut s = STRIKE;
        s.bearing_x = bx;
        draw_png(&quadrants(), s, 16.0)
    };
    let (zero, right, left) = (at(0), at(4), at(-4));
    assert_eq!(right.origin[0] - zero.origin[0], 8.0, "+4 px × 2");
    assert_eq!(left.origin[0] - zero.origin[0], -8.0, "−4 px × 2");
    assert_eq!(right.rgba8, zero.rgba8);
    assert_eq!(left.size, zero.size);
}

/// Several strikes: the exact size, else the nearest larger, else the largest (the nearest
/// smaller for a size above them all). Each strike's bitmap is one solid colour.
#[test]
fn nearest_strike_is_chosen() {
    let solid = |c: [u8; 4]| encode(8, 8, png::ColorType::Rgba, &c.repeat(64));
    let (a, b, c) = (solid(RED), solid(GREEN), solid(MAGENTA));
    let at = |ppem: u8| strike(ppem, ppem, 8, 8);
    let font = fin_testfonts::test_emoji_strikes(&[(&a, at(8)), (&b, at(16)), (&c, at(32))]);
    let colour = |size: f64| {
        let r = draw(&case(font.clone(), emoji_word(), size)).0;
        px(&r, r.size.width / 2, r.size.height / 2)
    };
    assert_eq!(colour(8.0), RED, "exact");
    assert_eq!(colour(16.0), GREEN, "exact");
    assert_eq!(colour(12.0), GREEN, "between 8 and 16: the larger");
    assert_eq!(colour(20.0), MAGENTA, "between 16 and 32: the larger");
    assert_eq!(colour(4.0), RED, "below all: the smallest");
    assert_eq!(colour(100.0), MAGENTA, "above all: the largest");
}

// ---- PNG decoding ----------------------------------------------------------------------

fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = (data.len() as u32).to_be_bytes().to_vec();
    let body = [kind.as_slice(), data].concat();
    out.extend(&body);
    out.extend(crc32(&body).to_be_bytes());
    out
}

fn adler32(len: usize) -> u32 {
    // The Adler-32 of `len` zero bytes: a stays 1, b grows by 1 per byte.
    (((len as u64) % 65_521) as u32) << 16 | 1
}

/// A zlib stream of `n` zero bytes in fixed-Huffman blocks (a 258-byte match at distance 1
/// costs 13 bits: about 160 : 1).
fn deflate_zeros(n: usize) -> Vec<u8> {
    struct Bits(Vec<u8>, u32);
    impl Bits {
        fn put(&mut self, v: u32, n: u32, msb_first: bool) {
            for i in 0..n {
                let bit = if msb_first {
                    (v >> (n - 1 - i)) & 1
                } else {
                    (v >> i) & 1
                };
                if self.1.is_multiple_of(8) {
                    self.0.push(0);
                }
                *self.0.last_mut().unwrap() |= (bit as u8) << (self.1 % 8);
                self.1 += 1;
            }
        }
    }
    let mut b = Bits(vec![0x78, 0x01], 16);
    b.put(1, 1, false); // final block
    b.put(1, 2, false); // fixed Huffman
    b.put(0b0011_0000, 8, true); // literal 0
    let mut left = n - 1;
    while left >= 258 {
        b.put(0b1100_0101, 8, true); // length 258 (symbol 285)
        b.put(0, 5, true); // distance 1
        left -= 258;
    }
    for _ in 0..left {
        b.put(0b0011_0000, 8, true);
    }
    b.put(0, 7, true); // end of block
    let mut out = b.0;
    out.extend(adler32(n).to_be_bytes());
    out
}

/// A zlib stream of `data` in stored blocks.
fn stored(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    let mut chunks = data.chunks(65_535).peekable();
    while let Some(c) = chunks.next() {
        out.push(u8::from(chunks.peek().is_none()));
        out.extend((c.len() as u16).to_le_bytes());
        out.extend((!(c.len() as u16)).to_le_bytes());
        out.extend(c);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &v in data {
        a = (a + u32::from(v)) % 65_521;
        b = (b + a) % 65_521;
    }
    out.extend(((b << 16) | a).to_be_bytes());
    out
}

fn png_from(
    w: u32,
    h: u32,
    colour: u8,
    depth: u8,
    interlace: u8,
    extra: &[Vec<u8>],
    idat: &[u8],
) -> Vec<u8> {
    let mut ihdr = w.to_be_bytes().to_vec();
    ihdr.extend(h.to_be_bytes());
    ihdr.extend([depth, colour, 0, 0, interlace]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    out.extend(chunk(b"IHDR", &ihdr));
    for e in extra {
        out.extend(e);
    }
    out.extend(chunk(b"IDAT", idat));
    out.extend(chunk(b"IEND", &[]));
    out
}

fn first_px(png: &[u8]) -> CaptionRaster {
    // A 2×2 bitmap at 2 ppem, drawn at 8: ×4.
    draw_png(png, strike(2, 2, 2, 2), 8.0)
}

/// Palette PNGs with a `tRNS` chunk: each index's alpha, premultiplied.
#[test]
fn indexed_with_trns_decodes() {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, 2, 2);
    enc.set_color(png::ColorType::Indexed);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_palette(vec![255, 0, 0, 0, 255, 0]);
    enc.set_trns(vec![255, 128]);
    let mut w = enc.write_header().unwrap();
    w.write_image_data(&[0, 1, 1, 0]).unwrap();
    w.finish().unwrap();
    let r = first_px(&out);
    assert_eq!((r.size.width, r.size.height), (8, 8));
    // Four 4×4 blocks (×4 up): red opaque, green at alpha 128 → [0, 128, 0, 128].
    assert_eq!(px(&r, 1, 1), RED);
    assert_eq!(px(&r, 6, 1), [0, 128, 0, 128]);
    assert_eq!(px(&r, 1, 6), [0, 128, 0, 128]);
}

/// A 1-bit grey PNG with a transparent grey value: expanded to 8 bits, that value clear.
#[test]
fn low_bit_grey_with_trns_decodes() {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, 2, 2);
    enc.set_color(png::ColorType::Grayscale);
    enc.set_depth(png::BitDepth::One);
    enc.set_trns(vec![0, 0]); // grey 0 is transparent
    let mut w = enc.write_header().unwrap();
    // Two rows of two bits, each row padded to a byte: [0, 1] and [1, 0].
    w.write_image_data(&[0b0100_0000, 0b1000_0000]).unwrap();
    w.finish().unwrap();
    let r = first_px(&out);
    assert_eq!(px(&r, 1, 1), [0; 4], "grey 0: transparent");
    assert_eq!(px(&r, 6, 1), [255; 4], "grey 1: white, opaque");
    assert_eq!(px(&r, 1, 6), [255; 4]);
}

/// An Adam7 interlaced PNG (built here: one stored block) decodes to its image.
#[test]
fn adam7_interlaced_decodes() {
    let value = |x: usize, y: usize| (x * 30 + y * 7) as u8;
    let passes: [(usize, usize, usize, usize); 7] = [
        (0, 0, 8, 8),
        (4, 0, 8, 8),
        (0, 4, 4, 8),
        (2, 0, 4, 4),
        (0, 2, 2, 4),
        (1, 0, 2, 2),
        (0, 1, 1, 2),
    ];
    let mut raw = Vec::new();
    for (x0, y0, dx, dy) in passes {
        let (w, h) = ((8 - x0).div_ceil(dx), (8 - y0).div_ceil(dy));
        if w == 0 || h == 0 {
            continue;
        }
        for j in 0..h {
            raw.push(0);
            raw.extend((0..w).map(|i| value(x0 + i * dx, y0 + j * dy)));
        }
    }
    let png = png_from(8, 8, 0, 8, 1, &[], &stored(&raw));
    let r = draw_png(&png, strike(8, 8, 8, 8), 8.0);
    assert_eq!((r.size.width, r.size.height), (8, 8));
    for y in 0..8 {
        for x in 0..8 {
            let v = value(x as usize, y as usize);
            assert_eq!(px(&r, x, y), [v, v, v, 255], "({x}, {y})");
        }
    }
}

/// An 8×8 header whose data inflates to 64 MiB (a ~160 : 1 stream of 400 KB): only the 72
/// bytes the header implies are ever inflated, so the work and the memory are bounded by the
/// header (and its 512 px limit), whatever the stream holds; the glyph is drawn from them.
#[test]
fn inflation_past_the_header_is_bounded() {
    let n = 64 * 1024 * 1024;
    let bomb = deflate_zeros(n);
    assert!(bomb.len() < 600_000, "{} bytes", bomb.len());
    let png = png_from(8, 8, 0, 8, 0, &[], &bomb);
    let r = draw_png(&png, strike(8, 8, 8, 8), 8.0);
    assert_eq!((r.size.width, r.size.height), (8, 8), "the header's 8 × 8");
    assert!(
        r.rgba8.chunks(4).all(|p| p == [0, 0, 0, 255]),
        "the zeros it holds"
    );
}

// ---- The catalog's font ----------------------------------------------------------------

/// The catalog's Noto Color Emoji is the bitmap build: CBLC and CBDT, no COLR.
#[test]
fn catalog_emoji_font_is_the_cbdt_build() {
    let Some(data) = cached(NOTO_EMOJI) else {
        return;
    };
    let f = swash::FontRef::from_index(&data, 0).unwrap();
    for tag in [b"CBLC", b"CBDT"] {
        assert!(f.table(swash::tag_from_bytes(tag)).is_some(), "{tag:?}");
    }
    assert!(f.table(swash::tag_from_bytes(b"COLR")).is_none(), "no COLR");
}

/// Real emoji beside real text: Noto Sans for "Hi", Noto Color Emoji for the face.
#[test]
fn real_noto_emoji_mixed_t0() {
    let (Some(sans), Some(emoji)) = (cached(NOTO_SANS), cached(NOTO_EMOJI)) else {
        return;
    };
    let mut c = case(sans, "Hi\u{1F600}", 64.0);
    c.faces.push(emoji);
    let (r, _, shaped) = draw(&c);
    let glyphs = &shaped.words[0].glyphs;
    assert_eq!(glyphs.len(), 3);
    assert_eq!(
        glyphs[2].font, NOTO_EMOJI,
        "the face comes from the emoji font"
    );
    // The emoji is colour, not the fill: many distinct, mostly opaque colours.
    let colours: std::collections::BTreeSet<[u8; 4]> = r
        .rgba8
        .chunks(4)
        .map(|p| p.try_into().unwrap())
        .filter(|p: &[u8; 4]| p[3] == 255)
        .collect();
    assert!(colours.len() > 20, "{} opaque colours", colours.len());
    assert!(
        r.rgba8
            .chunks(4)
            .all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3])
    );
    assert_t0("real-noto-emoji-mixed", &r);
}

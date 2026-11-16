//! Caption animation in the raster (6D Task 20, Decision 19): each word's `opacity` and
//! `offset` applied while the block bitmap is built (its stroke with it), a word whose
//! `scale ≠ 1` drawn as its own quad rasterised ×2 (or into the block in `Inline` mode), line
//! boxes following their words, sanitised animation fields, the limits counting the quads, and
//! the cache keeping a quad across the scales of a pop.
//!
//! Drawn with `TestSans` (generated in code: each glyph a rectangle 50 units in from each side
//! of its advance, 0…700 units above the baseline), so pixels are probed at known places.

use std::collections::BTreeMap;
use std::sync::Arc;

use fin_captions::{CaptionRaster, FontBytes, QUAD_OVERSAMPLE, RasterCache, Scaled, raster};
use fin_core::eval::{CaptionPaint, CaptionPlan, PaintBox, PaintStroke, WordPlan};
use fin_core::layout::{Align, FaceRef, Measured, TextMeasurer, TextRequest, TextStyle};
use fin_core::time::Rational;
use fin_text::{Measurer, ShapedText};
use sha2::{Digest, Sha256};

const FILL: [f64; 4] = [1.0, 0.9, 0.2, 1.0];
const STROKE: [f64; 4] = [0.0, 0.0, 0.0, 1.0];
const BOX: [f64; 4] = [0.1, 0.1, 0.1, 0.6];
const HIGHLIGHT: [f64; 4] = [0.2, 0.8, 1.0, 1.0];
/// The advances (units) of each word's first glyph: 'H', 'c', 'w'.
const FIRST: [f64; 3] = [650.0, 500.0, 800.0];
const SIZE: f64 = 48.0;

#[derive(Default)]
struct MapBytes(BTreeMap<String, Arc<[u8]>>);

impl FontBytes for MapBytes {
    fn get(&self, sha256: &str) -> Option<Arc<[u8]>> {
        self.0.get(sha256).cloned()
    }
}

fn paint(stroke: bool, background: bool) -> CaptionPaint {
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
        highlight: Some(HIGHLIGHT),
        origin: [100.25, 600.5],
    }
}

/// "Hello caption" on the first line, "world" on the second (48 px, 300 px wide), unanimated.
fn prepare(paint: CaptionPaint, size: f64) -> (CaptionPlan, ShapedText, MapBytes) {
    let data = fin_testfonts::test_sans();
    let sha: String = Sha256::digest(&data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let info = fin_text::font_info(&data).unwrap().remove(0);
    let mut bytes = MapBytes::default();
    bytes.0.insert(sha.clone(), data.into());
    let words = ["Hello", "caption", "world"];
    let req = TextRequest {
        words: words.iter().map(|w| w.to_string()).collect(),
        style: TextStyle {
            family: info.family.clone(),
            weight: info.weight,
            italic: false,
            size,
            line_height: 1.25,
            letter_spacing: 0.0,
            align: Align::Center,
        },
        faces: vec![FaceRef {
            sha256: sha,
            face: 0,
            family: info.family,
            weight: info.weight,
            italic: false,
        }],
        max_width: Some(300.0 * size / SIZE),
        max_lines: None,
    };
    let fonts = Arc::new(bytes);
    let m = Measurer::new(fonts.clone());
    let Measured::Layout(layout) = m.measure(&req).unwrap() else {
        panic!("the font is present")
    };
    let shaped = fin_captions::shaped_text(m.shape(&req).unwrap()).unwrap();
    drop(m);
    let t = |n: i64| Rational::new(n, 2).unwrap();
    let plan = CaptionPlan {
        words: words
            .iter()
            .enumerate()
            .map(|(i, w)| WordPlan::still(w.to_string(), t(i as i64), t(i as i64 + 1), false))
            .collect(),
        style: "default".into(),
        paint,
        layout: Some(layout),
        unmeasured: None,
    };
    let fonts = Arc::try_unwrap(fonts)
        .ok()
        .expect("the measurer is dropped");
    (plan, shaped, fonts)
}

fn q(v: f64) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

fn premul(c: [f64; 4]) -> [u8; 4] {
    [q(c[0] * c[3]), q(c[1] * c[3]), q(c[2] * c[3]), q(c[3])]
}

/// `c` at `opacity`.
fn faded(c: [f64; 4], opacity: f64) -> [u8; 4] {
    premul([c[0], c[1], c[2], c[3] * opacity])
}

fn near(got: [u8; 4], want: [u8; 4], what: &str) {
    let d = got.iter().zip(&want).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(d <= Some(1), "{what}: {got:?} vs {want:?}");
}

/// The pixel of a bitmap of `size` whose top-left is `origin` (frame px) at `scale` covering
/// frame point `(x, y)`, or transparent outside it.
fn pixel(rgba8: &[u8], size: (u32, u32), origin: [f64; 2], scale: f64, x: f64, y: f64) -> [u8; 4] {
    let px = ((x - origin[0]) * scale).floor();
    let py = ((y - origin[1]) * scale).floor();
    if px < 0.0 || py < 0.0 || px >= f64::from(size.0) || py >= f64::from(size.1) {
        return [0; 4];
    }
    let i = (py as usize * size.0 as usize + px as usize) * 4;
    rgba8[i..i + 4].try_into().unwrap()
}

fn at(r: &CaptionRaster, scale: f64, x: f64, y: f64) -> [u8; 4] {
    pixel(
        &r.rgba8,
        (r.size.width, r.size.height),
        r.origin,
        scale,
        x,
        y,
    )
}

/// Frame px of the centre of word `w`'s first glyph (unanimated).
fn centre(plan: &CaptionPlan, shaped: &ShapedText, w: usize) -> (f64, f64) {
    let g = &shaped.words[w].glyphs[0];
    let em = f64::from(g.size) / 1000.0;
    let x = plan.paint.origin[0] + f64::from(g.x) + FIRST[w] / 2.0 * em;
    let y = plan.paint.origin[1] + f64::from(g.y) - 350.0 * em;
    (x, y)
}

/// Frame px just above word `w`'s first glyph: inside its 3 px outline, outside its fill.
fn above(plan: &CaptionPlan, shaped: &ShapedText, w: usize) -> (f64, f64) {
    let g = &shaped.words[w].glyphs[0];
    let em = f64::from(g.size) / 1000.0;
    let (x, _) = centre(plan, shaped, w);
    (x, plan.paint.origin[1] + f64::from(g.y) - 700.0 * em - 1.5)
}

/// The word box's centre in frame px.
fn box_centre(plan: &CaptionPlan, w: usize) -> [f64; 2] {
    let l = plan.layout.as_ref().unwrap();
    let b = &l.words[w];
    let line = &l.lines[b.line as usize];
    [
        plan.paint.origin[0] + (f64::from(b.x) + f64::from(b.width) / 2.0) / 64.0,
        plan.paint.origin[1] + (f64::from(line.top) + f64::from(line.height) / 2.0) / 64.0,
    ]
}

#[test]
fn fade_word_opacity_in_bitmap() {
    let (mut plan, shaped, fonts) = prepare(paint(false, false), SIZE);
    plan.words[1].opacity = 0.5;
    plan.words[2].opacity = 0.0;
    let r = raster(&plan, &shaped, &fonts, 1.0).unwrap();
    assert!(r.quads.is_empty());
    let (x, y) = centre(&plan, &shaped, 0);
    assert_eq!(at(&r, 1.0, x, y), premul(FILL), "a word at opacity 1");
    let (x, y) = centre(&plan, &shaped, 1);
    near(at(&r, 1.0, x, y), faded(FILL, 0.5), "a word at opacity ½");
    let (x, y) = centre(&plan, &shaped, 2);
    assert_eq!(
        at(&r, 1.0, x, y),
        [0; 4],
        "a word at opacity 0 is not drawn"
    );
}

/// The stroke fades with its word: each word's outline takes that word's opacity.
#[test]
fn fade_fades_each_words_stroke() {
    let (mut plan, shaped, fonts) = prepare(paint(true, false), SIZE);
    plan.words[1].opacity = 0.5;
    plan.words[2].opacity = 0.0;
    let r = raster(&plan, &shaped, &fonts, 1.0).unwrap();
    let (x, y) = above(&plan, &shaped, 0);
    assert_eq!(at(&r, 1.0, x, y), premul(STROKE), "word 0's outline");
    let (x, y) = above(&plan, &shaped, 1);
    near(
        at(&r, 1.0, x, y),
        faded(STROKE, 0.5),
        "word 1's outline at ½",
    );
    let (x, y) = above(&plan, &shaped, 2);
    assert_eq!(at(&r, 1.0, x, y), [0; 4], "word 2's outline is not drawn");
    // Unanimated, the same outline is opaque (the union of Task 19).
    let (still, _, _) = prepare(paint(true, false), SIZE);
    let s = raster(&still, &shaped, &fonts, 1.0).unwrap();
    assert_eq!(at(&s, 1.0, x, y), premul(STROKE));
}

#[test]
fn slide_up_offset() {
    let (still, shaped, fonts) = prepare(paint(true, false), SIZE);
    let base = raster(&still, &shaped, &fonts, 1.0).unwrap();
    let mut plan = still.clone();
    for w in &mut plan.words {
        w.offset = [0.0, 10.0];
    }
    let r = raster(&plan, &shaped, &fonts, 1.0).unwrap();
    // Every word 10 frame px lower: the same bitmap, its origin 10 px down.
    assert_eq!(r.size, base.size);
    assert_eq!(r.rgba8, base.rgba8);
    assert_eq!(r.origin, [base.origin[0], base.origin[1] + 10.0]);
    // At ×2, offsets are frame px: 20 output px.
    let r2 = raster(&plan, &shaped, &fonts, 2.0).unwrap();
    let b2 = raster(&still, &shaped, &fonts, 2.0).unwrap();
    assert_eq!((r2.size, &r2.rgba8), (b2.size, &b2.rgba8));
    assert_eq!(r2.origin[1], b2.origin[1] + 10.0);
    // A word moved alone: its glyph lands 10 px lower, the others stay.
    let mut one = still.clone();
    one.words[2].offset = [0.0, 10.0];
    let r = raster(&one, &shaped, &fonts, 1.0).unwrap();
    let (x, _) = centre(&still, &shaped, 2);
    let baseline = still.paint.origin[1] + f64::from(shaped.words[2].glyphs[0].y);
    assert_eq!(
        at(&base, 1.0, x, baseline + 5.0),
        [0; 4],
        "below the unmoved glyph"
    );
    assert_eq!(
        at(&r, 1.0, x, baseline + 5.0),
        premul(FILL),
        "inside the moved glyph"
    );
    let (hx, hy) = centre(&still, &shaped, 0);
    assert_eq!(at(&r, 1.0, hx, hy), premul(FILL), "unmoved word");
}

/// A line's background box follows its words: their common offset, and the largest of their
/// opacities (so it fades in with the first word and never jumps).
#[test]
fn line_box_follows_its_words() {
    let (still, shaped, fonts) = prepare(paint(false, true), SIZE);
    let base = raster(&still, &shaped, &fonts, 1.0).unwrap();
    let mut slide = still.clone();
    for w in &mut slide.words {
        w.offset = [0.0, 8.0];
        w.opacity = 0.5;
    }
    let r = raster(&slide, &shaped, &fonts, 1.0).unwrap();
    assert_eq!(r.origin[1], base.origin[1] + 8.0, "the boxes move too");
    let line = &still.layout.as_ref().unwrap().lines[0];
    let [ox, oy] = still.paint.origin;
    let mid = ox + (f64::from(line.x) + f64::from(line.width) / 2.0) / 64.0;
    let top = oy + f64::from(line.top) / 64.0;
    near(
        at(&r, 1.0, mid, top + 8.0 + 1.5),
        faded(BOX, 0.5),
        "the box at ½",
    );
    // Fade: word 0 at ¼, the others 0: the first line's box at ¼, the second's absent.
    let mut fade = still.clone();
    fade.words[0].opacity = 0.25;
    fade.words[1].opacity = 0.0;
    fade.words[2].opacity = 0.0;
    let r = raster(&fade, &shaped, &fonts, 1.0).unwrap();
    near(
        at(&r, 1.0, mid, top + 1.5),
        faded(BOX, 0.25),
        "line 0's box",
    );
    let line1 = &still.layout.as_ref().unwrap().lines[1];
    let mid1 = ox + (f64::from(line1.x) + f64::from(line1.width) / 2.0) / 64.0;
    // Near its bottom: line 0's padded box reaches 10 px into line 1.
    let bottom1 = oy + f64::from(line1.top + line1.height) / 64.0;
    assert_eq!(at(&r, 1.0, mid1, bottom1 - 1.5), [0; 4], "line 1's box");
    let r = raster(&still, &shaped, &fonts, 1.0).unwrap();
    assert_eq!(
        at(&r, 1.0, mid1, bottom1 - 1.5),
        premul(BOX),
        "line 1's box, still"
    );
}

#[test]
fn karaoke_colours() {
    let (mut plan, shaped, fonts) = prepare(paint(false, false), SIZE);
    // At the start of word 1 (the preset's fields): words 0 and 1 spoken, word 2 to come.
    plan.words[1].active = true;
    plan.words[0].color = Some(HIGHLIGHT);
    plan.words[1].color = Some(HIGHLIGHT);
    plan.words[2].opacity = 0.6;
    let r = raster(&plan, &shaped, &fonts, 1.0).unwrap();
    for w in [0, 1] {
        let (x, y) = centre(&plan, &shaped, w);
        assert_eq!(at(&r, 1.0, x, y), premul(HIGHLIGHT), "spoken word {w}");
    }
    let (x, y) = centre(&plan, &shaped, 2);
    near(
        at(&r, 1.0, x, y),
        faded(FILL, 0.6),
        "the word to come at 60 %",
    );
}

/// A word whose scale is not 1 is its own quad: rasterised at twice the output scale, with its
/// stroke, colour and opacity, at its unscaled place, scaled about its box's centre by
/// [`fin_captions::WordQuad::placed`]; the block leaves it out (its line's box stays).
#[test]
fn scaled_word_is_a_quad_at_twice_the_scale() {
    let (mut plan, shaped, fonts) = prepare(paint(true, true), SIZE);
    plan.words[1].active = true;
    plan.words[1].scale = 1.15;
    plan.words[1].opacity = 0.5;
    let scale = 1.5;
    let r = raster(&plan, &shaped, &fonts, scale).unwrap();
    assert_eq!(r.quads.len(), 1);
    let quad = &r.quads[0];
    assert_eq!(quad.word, 1);
    assert_eq!(QUAD_OVERSAMPLE, 2.0);
    let qs = scale * QUAD_OVERSAMPLE;
    // The quad's bitmap is its rect at twice the output scale.
    assert!((f64::from(quad.size.width) - quad.rect[2] * qs).abs() < 1e-9);
    assert!((f64::from(quad.size.height) - quad.rect[3] * qs).abs() < 1e-9);
    assert_eq!(quad.centre, box_centre(&plan, 1));
    // The word is in the quad, highlighted and at ½, and not in the block, whose box remains.
    let (x, y) = centre(&plan, &shaped, 1);
    let size = (quad.size.width, quad.size.height);
    let origin = [quad.rect[0], quad.rect[1]];
    near(
        pixel(&quad.rgba8, size, origin, qs, x, y),
        faded(HIGHLIGHT, 0.5),
        "the quad's fill",
    );
    let (sx, sy) = above(&plan, &shaped, 1);
    near(
        pixel(&quad.rgba8, size, origin, qs, sx, sy),
        faded(STROKE, 0.5),
        "the quad's stroke",
    );
    near(at(&r, scale, x, y), premul(BOX), "the block keeps the box");
    let (hx, hy) = centre(&plan, &shaped, 0);
    assert_eq!(at(&r, scale, hx, hy), premul(FILL), "the other words stay");
    // Placed about the box centre.
    let [cx, cy] = quad.centre;
    let p = quad.placed(1.15);
    let want = [
        cx + (quad.rect[0] - cx) * 1.15,
        cy + (quad.rect[1] - cy) * 1.15,
        quad.rect[2] * 1.15,
        quad.rect[3] * 1.15,
    ];
    assert_eq!(p, want);
    assert_eq!(quad.placed(1.0), quad.rect);
    // An offset moves the quad's rect and its centre.
    plan.words[1].offset = [3.0, -4.0];
    let moved = raster(&plan, &shaped, &fonts, scale).unwrap();
    let m = &moved.quads[0];
    // The same bitmap (zeno accumulates in absolute `f32` coordinates: an edge byte may round
    // the other way), 9 and 12 output px away.
    assert_eq!(m.size, quad.size);
    let off = m
        .rgba8
        .iter()
        .zip(&quad.rgba8)
        .filter(|(a, b)| a.abs_diff(**b) > 1);
    assert_eq!(off.count(), 0, "the moved quad's bytes");
    assert_eq!(m.centre, [cx + 3.0, cy - 4.0]);
    assert_eq!(
        [m.rect[0], m.rect[1]],
        [quad.rect[0] + 3.0, quad.rect[1] - 4.0]
    );
}

/// `Inline` draws a scaled word into the block, its outlines scaled about its box's centre.
#[test]
fn inline_scaled_word_in_block() {
    let (mut plan, shaped, fonts) = prepare(paint(false, false), SIZE);
    plan.words[1].scale = 1.5;
    let r = fin_captions::raster_with(&plan, &shaped, &fonts, 1.0, Scaled::Inline).unwrap();
    assert!(r.quads.is_empty());
    let (x, y) = centre(&plan, &shaped, 1);
    let [cx, cy] = box_centre(&plan, 1);
    let (sx, sy) = (cx + (x - cx) * 1.5, cy + (y - cy) * 1.5);
    assert_eq!(
        at(&r, 1.0, sx, sy),
        premul(FILL),
        "the scaled glyph's centre"
    );
    // The 'c' is 400 × 700 units: at ×1.5, 0.45 of its width out from its centre is inside;
    // unscaled it is not.
    let em = SIZE / 1000.0;
    let edge = sx + 0.4 * 400.0 * em * 1.5 - 0.5;
    assert_eq!(at(&r, 1.0, edge, sy), premul(FILL), "inside the scaled ink");
    let still = raster(&prepare(paint(false, false), SIZE).0, &shaped, &fonts, 1.0).unwrap();
    assert_eq!(
        at(&still, 1.0, x + 0.4 * 400.0 * em * 1.5 - 0.5, y),
        [0; 4],
        "outside the unscaled ink"
    );
    // Quads mode (the default) leaves it to its quad.
    let q = raster(&plan, &shaped, &fonts, 1.0).unwrap();
    assert_eq!(q.quads.len(), 1);
}

/// Non-finite animation fields never reach the bitmap: a NaN opacity or scale draws nothing
/// of the word, a NaN offset is none; no bitmap holds colour above alpha.
#[test]
fn non_finite_animation_fields_are_sanitised() {
    let (still, shaped, fonts) = prepare(paint(true, true), SIZE);
    let base = raster(&still, &shaped, &fonts, 1.0).unwrap();
    let mut plan = still.clone();
    plan.words[0].offset = [f64::NAN, f64::INFINITY];
    let r = raster(&plan, &shaped, &fonts, 1.0).unwrap();
    assert_eq!(
        (r.size, &r.rgba8, r.origin),
        (base.size, &base.rgba8, base.origin)
    );
    for bad in [f64::NAN, f64::NEG_INFINITY, -1.0, 0.0] {
        let mut plan = still.clone();
        plan.words[1].opacity = bad;
        plan.words[2].scale = bad;
        let r = raster(&plan, &shaped, &fonts, 1.0).unwrap();
        assert!(
            r.quads.is_empty(),
            "{bad}: a word scaled to nothing has no quad"
        );
        for (w, what) in [(1, "opacity"), (2, "scale")] {
            let (x, y) = centre(&plan, &shaped, w);
            assert_eq!(at(&r, 1.0, x, y), premul(BOX), "{what} {bad}: only its box");
        }
        for p in r.rgba8.chunks(4) {
            assert!(p[..3].iter().all(|&c| c <= p[3]), "premultiplied");
        }
    }
    let mut plan = still.clone();
    plan.words[1].opacity = 2.0;
    let r = raster(&plan, &shaped, &fonts, 1.0).unwrap();
    assert_eq!(r.rgba8, base.rgba8, "an opacity above 1 is 1");
    let mut plan = still;
    plan.words[1].scale = f64::INFINITY;
    let r = raster(&plan, &shaped, &fonts, 1.0).unwrap();
    assert!(r.quads.is_empty(), "an infinite scale draws nothing");
}

/// A quad is planned with the block: its ×2 bitmap counts against the raster limits before
/// anything is drawn.
#[test]
fn quads_count_against_the_limits() {
    // One word, as large as fits: its block (about 4 Mpx at ×8) is accepted, its ×2 quad
    // (four times that) is not.
    let size = 200.0;
    let (mut plan, shaped, fonts) = prepare(paint(false, false), size);
    for w in &mut plan.words[1..] {
        w.opacity = 0.0;
    }
    let scale = 8.0;
    let r = raster(&plan, &shaped, &fonts, scale).unwrap();
    let px = u64::from(r.size.width) * u64::from(r.size.height);
    assert!(
        px > fin_captions::MAX_RASTER_PIXELS / 4 && px <= fin_captions::MAX_RASTER_PIXELS,
        "{:?}",
        r.size
    );
    plan.words[0].scale = 1.15;
    let e = raster(&plan, &shaped, &fonts, scale).unwrap_err();
    assert_eq!(e.code, "MEDIA_LIMIT", "{e:?}");
    assert_eq!(e.details["limit"], "captionRaster");
    // Inline, the scaled word is drawn into the block instead (1.15² of it fits).
    let r = fin_captions::raster_with(&plan, &shaped, &fonts, scale, Scaled::Inline).unwrap();
    assert!(r.quads.is_empty());
}

/// The cache keeps a quad's bitmap across a pop: two states that differ only in a quad word's
/// scale are one entry (the scale is applied by `placed`); its bytes count the quads and the
/// entry's bookkeeping, not only the block.
#[test]
fn cache_reuses_a_quad_across_scales() {
    let (mut plan, shaped, fonts) = prepare(paint(true, false), SIZE);
    plan.words[1].scale = 1.05;
    let mut cache = RasterCache::new(fin_captions::CACHE_BYTES);
    let a = cache.get(&plan, &shaped, &fonts, 1.0).unwrap();
    plan.words[1].scale = 1.15;
    let b = cache.get(&plan, &shaped, &fonts, 1.0).unwrap();
    assert!(Arc::ptr_eq(&a, &b), "one entry for both scales");
    assert_eq!(cache.len(), 1);
    let quad_bytes: usize = a.quads.iter().map(|q| q.rgba8.len()).sum();
    assert!(quad_bytes > 0);
    assert!(
        cache.bytes() > a.rgba8.len() + quad_bytes,
        "{}",
        cache.bytes()
    );
    assert!(a.bytes() >= a.rgba8.len() + quad_bytes);
    // Back to 1: the word is in the block, another entry.
    plan.words[1].scale = 1.0;
    let c = cache.get(&plan, &shaped, &fonts, 1.0).unwrap();
    assert!(c.quads.is_empty());
    assert_eq!(cache.len(), 2);
    // Inline: the scale is drawn, so each scale is its own entry.
    plan.words[1].scale = 1.05;
    let d = cache
        .get_with(&plan, &shaped, &fonts, 1.0, Scaled::Inline)
        .unwrap();
    plan.words[1].scale = 1.15;
    let e = cache
        .get_with(&plan, &shaped, &fonts, 1.0, Scaled::Inline)
        .unwrap();
    assert!(!Arc::ptr_eq(&d, &e));
    assert_eq!(cache.len(), 4);
}

/// The T0 hashes of an animated block and its quad hold across architectures (CI's wasm32 run
/// executes this file too).
#[test]
fn animated_raster_t0() {
    let (mut plan, shaped, fonts) = prepare(paint(true, true), SIZE);
    plan.words[0].opacity = 0.75;
    plan.words[1].active = true;
    plan.words[1].scale = 1.1;
    plan.words[1].color = Some(HIGHLIGHT);
    plan.words[2].offset = [0.0, 6.5];
    plan.words[2].opacity = 0.4;
    let r = raster(&plan, &shaped, &fonts, 1.25).unwrap();
    let mut h = blake3::Hasher::new();
    h.update(b"fin-captions animated raster v1\0");
    for (size, origin, bytes) in std::iter::once((r.size, r.origin, &r.rgba8)).chain(
        r.quads
            .iter()
            .map(|q| (q.size, [q.rect[0], q.rect[1]], &q.rgba8)),
    ) {
        h.update(&size.width.to_le_bytes());
        h.update(&size.height.to_le_bytes());
        h.update(&origin[0].to_bits().to_le_bytes());
        h.update(&origin[1].to_bits().to_le_bytes());
        h.update(bytes);
    }
    let got = h.finalize().to_hex().to_string();
    let golden: serde_json::Value =
        serde_json::from_str(include_str!("golden/animate.json")).unwrap();
    if std::env::var("FIN_CAPTIONS_BLESS").is_ok_and(|v| v == "1") {
        let mut g = golden;
        g["hashes"]["animated-raster"] = serde_json::json!(got);
        let text = serde_json::to_string_pretty(&g).unwrap() + "\n";
        std::fs::write("tests/golden/animate.json", text).unwrap();
        return;
    }
    assert_eq!(
        golden["hashes"]["animated-raster"].as_str(),
        Some(got.as_str()),
        "the animated raster moved (bless with FIN_CAPTIONS_BLESS=1)"
    );
}

/// `paint` with a stroke of `width` frame px (black, under the yellow fill).
fn wide_stroke(width: f64) -> CaptionPaint {
    CaptionPaint {
        stroke: Some(PaintStroke {
            color: STROKE,
            width,
        }),
        ..paint(false, true)
    }
}

/// A popped word whose quad would reach another word's ink (here its wide stroke over its
/// neighbour's fill) is drawn into the block instead (plan Decision 18's order: every stroke
/// under every fill, which a quad drawn over the finished block cannot keep): the raster is the
/// inline one, bit for bit, with no quads.
#[test]
fn overlapping_pop_is_drawn_inline() {
    let (mut plan, shaped, fonts) = prepare(wide_stroke(8.0), SIZE);
    plan.words[1].active = true;
    plan.words[1].scale = 1.15;
    for scale in [1.0, 1.5] {
        let quads = raster(&plan, &shaped, &fonts, scale).unwrap();
        let inline = fin_captions::raster_with(&plan, &shaped, &fonts, scale, Scaled::Inline);
        assert_eq!(quads, inline.unwrap(), "at {scale}: the inline raster");
        assert!(quads.quads.is_empty());
    }
}

/// A pop whose quad stays clear of every other word's ink keeps its quad (with a stroke and at
/// a small scale; without a stroke at the peak).
#[test]
fn clear_pop_keeps_its_quad() {
    for (paint, scale) in [(wide_stroke(3.0), 1.02), (paint(false, true), 1.15)] {
        let (mut plan, shaped, fonts) = prepare(paint, SIZE);
        plan.words[1].scale = scale;
        let r = raster(&plan, &shaped, &fonts, 1.0).unwrap();
        assert_eq!(r.quads.len(), 1, "{scale}");
    }
}

/// The cache's quad entry (kept for every scale of the word) is not served at a scale where the
/// quad would overlap: there the inline raster is drawn and kept on its own.
#[test]
fn cache_draws_an_overlapping_pop_inline() {
    let (mut plan, shaped, fonts) = prepare(wide_stroke(8.0), SIZE);
    let mut cache = RasterCache::new(fin_captions::CACHE_BYTES);
    plan.words[1].scale = 1.01;
    let clear = cache.get(&plan, &shaped, &fonts, 1.0).unwrap();
    assert_eq!(clear.quads.len(), 1, "clear at 1.01");
    plan.words[1].scale = 1.15;
    let over = cache.get(&plan, &shaped, &fonts, 1.0).unwrap();
    let inline = fin_captions::raster_with(&plan, &shaped, &fonts, 1.0, Scaled::Inline).unwrap();
    assert_eq!(*over, inline);
    assert_eq!(cache.len(), 2);
    // Back to a clear scale: the quad entry again.
    plan.words[1].scale = 1.005;
    let again = cache.get(&plan, &shaped, &fonts, 1.0).unwrap();
    assert!(Arc::ptr_eq(&clear, &again));
    assert_eq!(cache.len(), 2);
}

/// A pop whose quad reaches only its neighbour's stroke keeps its quad while that stroke is
/// opaque (laid over itself it draws the same), but not when it is translucent at the word's
/// own opacity: the block lays such a stroke once where words meet, a quad over it twice.
#[test]
fn translucent_stroke_overlap_is_drawn_inline() {
    for (alpha, quads) in [(1.0, 1), (0.5, 0)] {
        let (mut plan, shaped, fonts) = prepare(paint(true, false), SIZE);
        plan.paint.stroke.as_mut().unwrap().color = [0.0, 0.0, 0.0, alpha];
        plan.words[1].scale = 1.15;
        let r = raster(&plan, &shaped, &fonts, 1.0).unwrap();
        assert_eq!(r.quads.len(), quads, "stroke alpha {alpha}");
        if quads == 0 {
            let inline = fin_captions::raster_with(&plan, &shaped, &fonts, 1.0, Scaled::Inline);
            assert_eq!(r, inline.unwrap());
        }
    }
}

/// Fills keep word order: a popped word's fill over an earlier word's is drawn as the block
/// draws it, so it keeps its quad (`inline_scaled_word_in_block`, "caption" at ×1.5 over
/// "Hello"), but over a later word's ("Hello" at ×1.5 over "caption") it would hide what the
/// block draws on top, so the block is drawn inline.
#[test]
fn pop_under_a_later_fill_is_drawn_inline() {
    let (mut plan, shaped, fonts) = prepare(paint(false, false), SIZE);
    plan.words[0].scale = 1.5;
    let r = raster(&plan, &shaped, &fonts, 1.0).unwrap();
    let inline = fin_captions::raster_with(&plan, &shaped, &fonts, 1.0, Scaled::Inline).unwrap();
    assert_eq!(r, inline);
    assert!(r.quads.is_empty());
}

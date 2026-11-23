//! `Measurer::shape` (6D Decision 18): the glyph-level twin of `measure`, over the same pass.
//!
//! Runs on every OS and on `wasm32-wasip1` (CI's wasm step runs `--test shape`): the shaped
//! output of the generated corpus and the cases below is pinned by `corpus/shaped.json`, so
//! the wasm32 run proves glyph ids and positions equal the native ones. `FIN_TEXT_BLESS=1`
//! rewrites that golden (native only).

mod common;

use std::collections::BTreeMap;
use std::sync::Arc;

use common::{Case, MapBytes, face_ref, layout_hash};
use fin_core::layout::{
    Align, FaceRef, Measured, TextLayout, TextMeasurer, TextRequest, TextStyle,
};
use fin_testfonts as tf;
use fin_text::{Measurer, Shaped, ShapedText, ShapedWord};
use serde::Deserialize;

/// The generated corpus fonts plus `kern` (`TestKern`) and `arabic` (`TestArabic`).
fn fonts() -> (Measurer, BTreeMap<String, FaceRef>) {
    let (mut bytes, mut refs) = common::generated_fonts();
    for (name, data) in [("kern", tf::test_kerned()), ("arabic", tf::test_arabic())] {
        let sha = bytes.add(data.clone());
        refs.insert(name.to_string(), face_ref(&sha, &data, 0));
    }
    (Measurer::new(Arc::new(bytes)), refs)
}

fn faces(refs: &BTreeMap<String, FaceRef>, names: &[&str]) -> Vec<FaceRef> {
    names.iter().map(|n| refs[*n].clone()).collect()
}

fn style(size: f64) -> TextStyle {
    TextStyle {
        family: "Test".into(),
        weight: 400,
        italic: false,
        size,
        line_height: 1.25,
        letter_spacing: 0.0,
        align: Align::Left,
    }
}

fn req(words: &[&str], faces: Vec<FaceRef>, size: f64) -> TextRequest {
    TextRequest {
        words: words.iter().map(|w| w.to_string()).collect(),
        style: style(size),
        faces,
        max_width: None,
        max_lines: None,
    }
}

fn layout(m: &Measurer, r: &TextRequest) -> TextLayout {
    match m.measure(r).unwrap() {
        Measured::Layout(l) => l,
        other => panic!("expected a layout, got {other:?}"),
    }
}

fn shape(m: &Measurer, r: &TextRequest) -> ShapedText {
    match m.shape(r).unwrap() {
        Shaped::Text(s) => s,
        other => panic!("expected glyphs, got {other:?}"),
    }
}

#[derive(Deserialize)]
struct Corpus {
    cases: Vec<Case>,
}

fn corpus() -> Vec<Case> {
    serde_json::from_str::<Corpus>(include_str!("corpus/generated.json"))
        .unwrap()
        .cases
}

/// One pinned request. `marks`: it shapes combining marks, which the shaper moves off the
/// baseline and may place left of their base.
struct Pinned {
    id: String,
    req: TextRequest,
    marks: bool,
}

/// The generated-corpus cases that shape combining marks.
const MARKED: [&str; 2] = ["combining-mark", "tracking-marks"];

/// The shaping cases beyond the 4C corpus, by id (none shapes a combining mark).
fn extra(refs: &BTreeMap<String, FaceRef>) -> Vec<(String, TextRequest)> {
    let mut wrapped = req(
        &["AV", "abc", "بتث", "de", "中x"],
        faces(refs, &["kern", "arabic", "han", "ttc#1"]),
        64.0,
    );
    wrapped.max_width = Some(300.0);
    vec![
        (
            "kern-pair".into(),
            req(&["AV", "VA"], faces(refs, &["kern"]), 100.0),
        ),
        (
            "arabic-latin".into(),
            req(
                &["abc", "بتث", "de"],
                faces(refs, &["sans", "arabic"]),
                100.0,
            ),
        ),
        (
            "arabic-first".into(),
            req(&["بت", "abc"], faces(refs, &["arabic", "sans"]), 100.0),
        ),
        ("mixed-wrapped".into(), wrapped),
    ]
}

/// Every request this file pins: the generated corpus, then [`extra`].
fn requests(refs: &BTreeMap<String, FaceRef>) -> Vec<Pinned> {
    let cases = corpus();
    for id in MARKED {
        assert!(cases.iter().any(|c| c.id == id), "{id} is a corpus case");
    }
    let mut all: Vec<Pinned> = cases
        .iter()
        .map(|c| {
            let fs = c.fonts.iter().map(|f| refs[f].clone()).collect();
            Pinned {
                id: c.id.clone(),
                req: c.request(fs),
                marks: MARKED.contains(&c.id.as_str()),
            }
        })
        .collect();
    all.extend(extra(refs).into_iter().map(|(id, req)| Pinned {
        id,
        req,
        marks: false,
    }));
    all
}

/// Glyph ids of `w`, left to right.
fn ids(w: &ShapedWord) -> Vec<u16> {
    w.glyphs.iter().map(|g| g.id).collect()
}

/// `v` px in 1/64 px, as fin-text rounds.
fn to_64(v: f32) -> i32 {
    (v * 64.0).round() as i32
}

/// A canonical text of `s` (floats by their bits), hashed with BLAKE3.
fn shaped_hash(s: &ShapedText) -> String {
    let mut text = String::new();
    for w in &s.words {
        let b = &w.word_box;
        text.push_str(&format!("{} {} {}", b.line, b.x, b.width));
        for g in &w.glyphs {
            text.push_str(&format!(
                " {}:{}:{}:{:08x}:{:08x}:{:08x}:{}",
                g.font,
                g.face,
                g.id,
                g.x.to_bits(),
                g.y.to_bits(),
                g.size.to_bits(),
                g.weight
            ));
        }
        text.push('\n');
    }
    blake3::hash(text.as_bytes()).to_hex().to_string()
}

/// Every 4C layout is byte-identical to its committed golden: the generated corpus here, the
/// real corpus too when the warmed cache is present (skipped with a notice otherwise).
#[test]
fn measure_unchanged_over_corpus() {
    let (m, refs) = fonts();
    let expected = common::expected();
    for c in corpus() {
        let fs = c.fonts.iter().map(|f| refs[f].clone()).collect();
        let l = layout(&m, &c.request(fs));
        assert_eq!(
            layout_hash(&l),
            expected.generated[&c.id],
            "{}: layout hash",
            c.id
        );
        let file = format!("tests/corpus/layouts/generated-{}.json", c.id);
        let want = std::fs::read_to_string(&file).unwrap();
        assert_eq!(
            serde_json::to_string_pretty(&l).unwrap() + "\n",
            want,
            "{file}"
        );
    }
    let real = common::real::real();
    let Some((bytes, refs)) = common::real::load(&real) else {
        return;
    };
    let m = Measurer::new(Arc::new(bytes));
    for c in &real.cases {
        let fs = c.fonts.iter().map(|k| refs[k].clone()).collect();
        let r = c.request(fs);
        let l = layout(&m, &r);
        assert_eq!(
            layout_hash(&l),
            expected.real[&c.id],
            "{}: layout hash",
            c.id
        );
        let file = format!("tests/corpus/layouts/real-{}.json", c.id);
        let want = std::fs::read_to_string(&file).unwrap();
        assert_eq!(
            serde_json::to_string_pretty(&l).unwrap() + "\n",
            want,
            "{file}"
        );
        let s = shape(&m, &r);
        let boxes: Vec<_> = s.words.iter().map(|w| w.word_box.clone()).collect();
        assert_eq!(boxes, l.words, "{}: shape's boxes are measure's", c.id);
    }
}

#[test]
fn shape_boxes_equal_measure_boxes() {
    let (m, refs) = fonts();
    for Pinned { id, req: r, marks } in requests(&refs) {
        let l = layout(&m, &r);
        let s = shape(&m, &r);
        let boxes: Vec<_> = s.words.iter().map(|w| w.word_box.clone()).collect();
        assert_eq!(boxes, l.words, "{id}");
        // Every glyph names a face the request lists, at the request's size, left to right,
        // on its line's baseline (combining marks: wherever the shaper moves them).
        for w in &s.words {
            // A word after `max_lines + 1` lines is not laid out: one past the last line, no
            // glyphs (#225).
            let Some(line) = l.lines.get(w.word_box.line as usize) else {
                assert_eq!(w.word_box.line as usize, l.lines.len(), "{id}");
                assert!(w.glyphs.is_empty(), "{id}: {w:?}");
                continue;
            };
            for g in &w.glyphs {
                assert!(
                    r.faces
                        .iter()
                        .any(|f| f.sha256 == g.font && f.face == g.face),
                    "{id}: {g:?}"
                );
                assert_eq!(g.size, r.style.size as f32, "{id}");
                assert_eq!(g.weight, r.style.weight, "{id}");
                if !marks {
                    assert_eq!(to_64(g.y), line.baseline, "{id}: {g:?}");
                }
            }
            if !marks {
                assert!(w.glyphs.windows(2).all(|p| p[0].x <= p[1].x), "{id}: {w:?}");
            }
        }
    }
    // Shaping leaves the cache as measuring does, and answers the same the second time.
    let r = &requests(&refs)[0].req;
    assert_eq!(shape(&m, r), shape(&m, r));
}

#[test]
fn shape_glyph_ids_kerned_pair() {
    let (m, refs) = fonts();
    let gid = |c| tf::glyph_id(&tf::KERN, c).unwrap();
    // 100 px: one font unit is 0.1 px. Uppercase advances 650 units, drawn 50..600.
    let s = shape(&m, &req(&["AV"], faces(&refs, &["kern"]), 100.0));
    let w = &s.words[0];
    assert_eq!(ids(w), [gid('A'), gid('V')], "two glyphs, no ligature");
    let step = w.glyphs[1].x - w.glyphs[0].x;
    let kerned = (650.0 + f32::from(tf::KERN_VALUE)) * 0.1;
    assert!((step - kerned).abs() < 1e-3, "V follows A by {step} px");
    assert!(step < 65.0, "less than A's advance");
    // The pair's ink: 50..(500 + 600) units, against 50..(650 + 600) unkerned.
    assert_eq!(w.word_box.width, (1100 - 50) * 64 / 10);
    let plain = layout(&m, &req(&["AV"], faces(&refs, &["sans"]), 100.0));
    assert_eq!(
        plain.words[0].width,
        (1250 - 50) * 64 / 10,
        "TestSans has no kerning"
    );
    assert!(w.word_box.width < plain.words[0].width);
    // `VA` is not a pair: its glyphs step by the full advance.
    let s = shape(&m, &req(&["VA"], faces(&refs, &["kern"]), 100.0));
    let step = s.words[0].glyphs[1].x - s.words[0].glyphs[0].x;
    assert!((step - 65.0).abs() < 1e-3, "{step}");
    let kern_sha = &refs["kern"].sha256;
    assert!(
        s.words[0]
            .glyphs
            .iter()
            .all(|g| &g.font == kern_sha && g.face == 0)
    );
}

#[test]
fn shape_bidi_mixed_run() {
    let (m, refs) = fonts();
    let arabic = |c| tf::glyph_id(&tf::ARABIC, c).unwrap();
    let sans = |c| tf::glyph_id(&tf::SANS, c).unwrap();
    // A left-to-right paragraph (first strong: `a`) with an Arabic word inside.
    let r = req(
        &["abc", "بتث", "de"],
        faces(&refs, &["sans", "arabic"]),
        100.0,
    );
    let s = shape(&m, &r);
    let [abc, ar, de] = &s.words[..] else {
        panic!("three words: {s:?}")
    };
    assert!(abc.word_box.x < ar.word_box.x && ar.word_box.x < de.word_box.x);
    assert_eq!(ids(abc), [sans('a'), sans('b'), sans('c')]);
    // The Arabic word reads right to left: its last letter is leftmost.
    assert_eq!(ids(ar), [arabic('ث'), arabic('ت'), arabic('ب')]);
    assert!(ar.glyphs.iter().all(|g| g.font == refs["arabic"].sha256));
    assert!(abc.glyphs.iter().all(|g| g.font == refs["sans"].sha256));
    // Positions: `abc` (1500 units) and the space (250) put the Arabic word's pen at 175 px;
    // its letters advance 60 px each and are drawn 5 px inside.
    let xs: Vec<f32> = ar.glyphs.iter().map(|g| g.x).collect();
    for (k, x) in xs.iter().enumerate() {
        assert!((x - (175.0 + 60.0 * k as f32)).abs() < 1e-3, "{xs:?}");
    }
    assert_eq!(ar.word_box.x, to_64(xs[0] + 5.0));
    assert_eq!(ar.word_box.width, (3 * 600 - 100) * 64 / 10);
    // A right-to-left paragraph (first strong: Arabic): the first word is on the right.
    let r = req(&["بت", "abc"], faces(&refs, &["arabic", "sans"]), 100.0);
    let (s, l) = (shape(&m, &r), layout(&m, &r));
    assert!(l.lines[0].rtl);
    assert!(s.words[0].word_box.x > s.words[1].word_box.x, "{s:?}");
    assert_eq!(ids(&s.words[0]), [arabic('ت'), arabic('ب')]);
    assert_eq!(ids(&s.words[1]), [sans('a'), sans('b'), sans('c')]);
    for w in &s.words {
        assert!(
            w.glyphs.windows(2).all(|p| p[0].x < p[1].x),
            "left to right: {w:?}"
        );
    }
}

#[test]
fn shape_fallback_face_recorded() {
    let (m, refs) = fonts();
    // `a` from TestSans, `中` from the fallback TestHan.
    let s = shape(&m, &req(&["a中"], faces(&refs, &["sans", "han"]), 100.0));
    let g = &s.words[0].glyphs;
    assert_eq!(g.len(), 2);
    assert_eq!(
        (g[0].font.as_str(), g[0].face, g[0].id),
        (
            refs["sans"].sha256.as_str(),
            0,
            tf::glyph_id(&tf::SANS, 'a').unwrap()
        )
    );
    assert_eq!(
        (g[1].font.as_str(), g[1].face, g[1].id),
        (
            refs["han"].sha256.as_str(),
            0,
            tf::glyph_id(&tf::HAN, '中').unwrap()
        )
    );
    // A fallback face inside a collection names the file's SHA-256 and its face index.
    let s = shape(&m, &req(&["中x"], faces(&refs, &["han", "ttc#1"]), 100.0));
    let g = &s.words[0].glyphs;
    assert_eq!(
        (g[1].font.as_str(), g[1].face, g[1].id),
        (
            refs["ttc#1"].sha256.as_str(),
            1,
            tf::glyph_id(&tf::LATIN_BOLD, 'x').unwrap()
        )
    );
    assert_eq!(g[0].font, refs["han"].sha256);
}

#[test]
fn shape_unavailable_is_measures_unavailable() {
    let (_, refs) = fonts();
    let mut partial = MapBytes::default();
    partial.add(tf::test_sans());
    let m = Measurer::new(Arc::new(partial));
    let r = req(&["a中"], faces(&refs, &["sans", "han"]), 20.0);
    let missing = vec![refs["han"].sha256.clone()];
    assert_eq!(
        m.shape(&r).unwrap(),
        Shaped::Unavailable {
            missing: missing.clone()
        }
    );
    assert_eq!(m.measure(&r).unwrap(), Measured::Unavailable { missing });
    // Validation is measure's.
    let err = m.shape(&req(&["a"], vec![], 20.0)).unwrap_err();
    assert_eq!(err.code, "INVALID_OP");
}

#[test]
fn shape_carries_weight() {
    let (m, refs) = fonts();
    // `TestVar` (variable on `wght`, default 400) with the static `TestHan` behind it.
    let at = |weight: u16| {
        let mut r = req(&["aa中"], faces(&refs, &["var", "han"]), 100.0);
        r.style.weight = weight;
        shape(&m, &r)
    };
    for weight in [400, 600, 700] {
        let s = at(weight);
        let g = &s.words[0].glyphs;
        assert_eq!(g.len(), 3, "{s:?}");
        // Every glyph draws at the weight it was shaped and measured at, the fallback's too.
        assert!(g.iter().all(|g| g.weight == weight), "{weight}: {g:?}");
        assert_eq!(g[2].font, refs["han"].sha256);
        // `a` advances 550 units at 400, +200 at 900, linearly (1 unit = 0.1 px).
        let delta = f32::from(tf::VARIABLE_DELTA) * f32::from(weight - 400) / 500.0;
        let step = g[1].x - g[0].x;
        assert!(
            (step - (550.0 + delta) * 0.1).abs() < 1e-3,
            "{weight}: {step}"
        );
    }
}

/// The ink box `(x, width)` in 1/64 px of `w`'s glyphs, each drawn `50..advance − 50` units
/// (`spec`'s default rectangle), as fin-text computes it.
fn rect_box(spec: &tf::Spec, w: &ShapedWord) -> (i32, i32) {
    let chars: Vec<char> = spec.chars.chars().collect();
    let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
    for g in &w.glyphs {
        let advance = f32::from((spec.advance)(chars[usize::from(g.id) - 1]));
        let scale = g.size / 1000.0;
        lo = lo.min(g.x + 50.0 * scale);
        hi = hi.max(g.x + (advance - 50.0) * scale);
    }
    (to_64(lo), to_64(hi) - to_64(lo))
}

#[test]
fn shape_glyphs_sit_in_their_boxes() {
    let (m, refs) = fonts();
    // Centred, right-aligned and tracked lines (LTR and RTL): each word's box is the ink of
    // exactly its glyphs where `shape` places them.
    for (id, spec) in [
        ("center", &tf::SANS),
        ("right", &tf::SANS),
        ("letter-spacing", &tf::SANS),
        ("tracking-right", &tf::SANS),
        ("tracking-rtl-center", &tf::RTL),
        ("rtl-lines", &tf::RTL),
    ] {
        let c = corpus().into_iter().find(|c| c.id == id).unwrap();
        let fs = c.fonts.iter().map(|f| refs[f].clone()).collect();
        let s = shape(&m, &c.request(fs));
        for w in &s.words {
            assert!(!w.glyphs.is_empty(), "{id}");
            let b = &w.word_box;
            assert_eq!(rect_box(spec, w), (b.x, b.width), "{id}: {w:?}");
        }
    }
    // Alignment moves a line's glyphs and boxes together: right-aligned, every glyph sits
    // where the left-aligned one does, shifted by its word's box.
    let mut r = req(&["one", "two"], faces(&refs, &["sans"]), 64.0);
    r.max_width = Some(400.0);
    let left = shape(&m, &r);
    for align in [Align::Center, Align::Right] {
        r.style.align = align;
        let moved = shape(&m, &r);
        for (a, b) in left.words.iter().zip(&moved.words) {
            let shift = (b.word_box.x - a.word_box.x) as f32 / 64.0;
            assert!(shift > 0.0, "{align:?}");
            for (ga, gb) in a.glyphs.iter().zip(&b.glyphs) {
                assert!((gb.x - ga.x - shift).abs() <= 1.0 / 64.0, "{align:?}");
            }
        }
    }
    // Tracking: 0.1 em at 100 px opens every gap inside a word by exactly 10 px.
    let mut r = req(&["WaW"], faces(&refs, &["sans"]), 100.0);
    let plain = shape(&m, &r);
    r.style.letter_spacing = 0.1;
    let tracked = shape(&m, &r);
    let steps = |s: &ShapedText| -> Vec<f32> {
        s.words[0]
            .glyphs
            .windows(2)
            .map(|p| p[1].x - p[0].x)
            .collect()
    };
    for (p, t) in steps(&plain).iter().zip(steps(&tracked)) {
        assert!((t - p - 10.0).abs() < 1e-3, "{p} -> {t}");
    }
}

#[derive(Debug, Default, Deserialize, serde::Serialize)]
struct ShapedGolden {
    /// Request id → [`shaped_hash`].
    shaped: BTreeMap<String, String>,
}

/// The shaped output equals `corpus/shaped.json` (blessed natively), so on `wasm32-wasip1`
/// glyph ids and positions are those of the native run.
#[test]
fn shape_wasm32_identical() {
    let (m, refs) = fonts();
    let hashes: BTreeMap<String, String> = requests(&refs)
        .iter()
        .map(|p| (p.id.clone(), shaped_hash(&shape(&m, &p.req))))
        .collect();
    if common::blessing() {
        let golden = ShapedGolden { shaped: hashes };
        let path = common::corpus_dir().join("shaped.json");
        std::fs::write(path, serde_json::to_string_pretty(&golden).unwrap() + "\n").unwrap();
        return;
    }
    let golden: ShapedGolden = serde_json::from_str(include_str!("corpus/shaped.json")).unwrap();
    assert_eq!(
        hashes, golden.shaped,
        "rerun with FIN_TEXT_BLESS=1 after review"
    );
}

/// Glyph-level facts of the real corpus' sequence and mark cases (audit RENDER-6), beyond
/// their layout goldens: an emoji sequence is one glyph, a decomposed letter shapes as the
/// precomposed one, a stress mark is a glyph of its own that moves nothing, and letter spacing
/// goes around a ZWJ sequence, never inside it.
#[test]
fn real_sequences_and_marks() {
    let real = common::real::real();
    let Some((bytes, refs)) = common::real::load(&real) else {
        return;
    };
    let m = Measurer::new(Arc::new(bytes));
    let emoji = &refs["noto-color-emoji:regular"].sha256;
    let shaped = |id: &str| {
        let c = real.cases.iter().find(|c| c.id == id).unwrap();
        let r = c.request(c.fonts.iter().map(|k| refs[k].clone()).collect());
        (shape(&m, &r), r)
    };
    for id in ["emoji-flag", "emoji-zwj-family", "emoji-skin-tone"] {
        let (s, _) = shaped(id);
        let g = &s.words[0].glyphs;
        assert!(
            g.len() == 1 && g[0].font == *emoji,
            "{id}: one emoji glyph, {g:?}"
        );
    }
    // `й` and `и` + U+0306 are the same glyphs and box.
    let (s, _) = shaped("decomposed-short-i");
    assert_eq!(ids(&s.words[0]), ids(&s.words[1]));
    assert_eq!(s.words[0].word_box.width, s.words[1].word_box.width);
    // `за́мок`, `замо́к`: five letters and a mark each; the mark moves no letter.
    let (s, r) = shaped("stress-mark");
    let mut bare = r.clone();
    bare.words = vec!["\u{437}\u{430}\u{43c}\u{43e}\u{43a}".into()];
    let letters = ids(&shape(&m, &bare).words[0]);
    for w in &s.words {
        let (marks, kept): (Vec<u16>, Vec<u16>) =
            ids(w).into_iter().partition(|g| !letters.contains(g));
        assert_eq!((marks.len(), kept), (1, letters.clone()), "{w:?}");
        assert_eq!(w.word_box.width, layout(&m, &bare).words[0].width);
        // Attached by GPOS mark-to-base: on the lowercase vowel's anchor, on its baseline
        // (no vertical offset), its origin moved left of the pen that follows the vowel.
        let g = &w.glyphs;
        let k = g.iter().position(|x| x.id == marks[0]).unwrap();
        let (base, next) = (&g[k - 1], &g[k + 1]);
        assert_eq!(g[k].y - base.y, 0.0, "{w:?}");
        assert!(base.x < g[k].x && g[k].x < next.x, "{w:?}");
    }
    // Over a capital the anchor is higher: GPOS raises the same mark (about 11.4 px at 64).
    let mut capital = r.clone();
    capital.words = vec!["\u{410}\u{301}".into()];
    let g = &shape(&m, &capital).words[0].glyphs;
    assert_eq!(g.len(), 2, "{g:?}");
    let raised = g[0].y - g[1].y;
    assert!((8.0..16.0).contains(&raised), "raised {raised} px: {g:?}");
    // `a` + ZWJ family + `b` is three clusters: two spacings of 0.25 em at 64 px.
    let (s, r) = shaped("tracking-zwj");
    assert_eq!(s.words[0].glyphs.len(), 3);
    let mut plain = r.clone();
    plain.style.letter_spacing = 0.0;
    let tracked = layout(&m, &r).width - layout(&m, &plain).width;
    assert_eq!(
        tracked,
        2 * 16 * 64,
        "spacing between the three clusters only"
    );
}

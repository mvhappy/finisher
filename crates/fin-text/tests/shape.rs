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
use fin_text::{Measurer, ShapedText, ShapedWord};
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
    m.shape(r).unwrap()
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

/// The shaping cases beyond the 4C corpus, by id.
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
fn requests(refs: &BTreeMap<String, FaceRef>) -> Vec<(String, TextRequest)> {
    let mut all: Vec<(String, TextRequest)> = corpus()
        .iter()
        .map(|c| {
            let fs = c.fonts.iter().map(|f| refs[f].clone()).collect();
            (c.id.clone(), c.request(fs))
        })
        .collect();
    all.extend(extra(refs));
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
                " {}:{}:{}:{:08x}:{:08x}:{:08x}",
                g.font,
                g.face,
                g.id,
                g.x.to_bits(),
                g.y.to_bits(),
                g.size.to_bits()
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
    for (id, r) in requests(&refs) {
        let l = layout(&m, &r);
        let s = shape(&m, &r);
        let boxes: Vec<_> = s.words.iter().map(|w| w.word_box.clone()).collect();
        assert_eq!(boxes, l.words, "{id}");
        // Every glyph names a face the request lists, at the request's size, left to right,
        // on its line's baseline (combining marks: wherever the shaper moves them).
        for w in &s.words {
            let line = &l.lines[w.word_box.line as usize];
            for g in &w.glyphs {
                assert!(
                    r.faces
                        .iter()
                        .any(|f| f.sha256 == g.font && f.face == g.face),
                    "{id}: {g:?}"
                );
                assert_eq!(g.size, r.style.size as f32, "{id}");
                if !id.contains("mark") {
                    assert_eq!(to_64(g.y), line.baseline, "{id}: {g:?}");
                }
            }
            if !id.contains("mark") {
                assert!(w.glyphs.windows(2).all(|p| p[0].x <= p[1].x), "{id}: {w:?}");
            }
        }
    }
    // Shaping leaves the cache as measuring does, and answers the same the second time.
    let r = &requests(&refs)[0].1;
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
fn shape_unavailable_is_font_missing() {
    let (_, refs) = fonts();
    let mut partial = MapBytes::default();
    partial.add(tf::test_sans());
    let m = Measurer::new(Arc::new(partial));
    let err = m
        .shape(&req(&["a中"], faces(&refs, &["sans", "han"]), 20.0))
        .unwrap_err();
    assert_eq!(err.code, "FONT_MISSING");
    assert_eq!(
        err.details["missing"],
        serde_json::json!([refs["han"].sha256])
    );
    // Validation is measure's.
    let err = m.shape(&req(&["a"], vec![], 20.0)).unwrap_err();
    assert_eq!(err.code, "INVALID_OP");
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
        .map(|(id, r)| (id.clone(), shaped_hash(&shape(&m, r))))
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

//! The work a request costs (audit RENDER-4): the 4C greedy loop's shapes (every candidate
//! line, so a line of k words costs k + 1), linear in the words over many short lines, and a
//! repeated request answered from a bounded memo (generated fonts; always run).

mod common;

use std::collections::BTreeMap;
use std::sync::Arc;

use common::{MapBytes, generated_fonts};
use fin_core::layout::{
    Align, FaceRef, Measured, TextLayout, TextMeasurer, TextRequest, TextStyle,
};
use fin_text::{Measurer, Shaped, ShapedText};

fn setup() -> (Arc<MapBytes>, BTreeMap<String, FaceRef>) {
    let (bytes, refs) = generated_fonts();
    (Arc::new(bytes), refs)
}

fn req(refs: &BTreeMap<String, FaceRef>, words: &[String], max: Option<f64>) -> TextRequest {
    TextRequest {
        words: words.to_vec(),
        style: TextStyle {
            family: "TestSans".into(),
            weight: 400,
            italic: false,
            size: 50.0,
            line_height: 1.25,
            letter_spacing: 0.0,
            align: Align::Center,
        },
        faces: vec![refs["sans"].clone()],
        max_width: max,
        max_lines: None,
    }
}

fn words(n: usize) -> Vec<String> {
    (0..n)
        .map(|i| ["ab", "abc", "a"][i % 3].to_string())
        .collect()
}

fn layout(m: &Measurer, r: &TextRequest) -> TextLayout {
    match m.measure(r).unwrap() {
        Measured::Layout(l) => l,
        other => panic!("expected a layout, got {other:?}"),
    }
}

fn shaped(m: &Measurer, r: &TextRequest) -> ShapedText {
    match m.shape(r).unwrap() {
        Shaped::Text(t) => t,
        other => panic!("expected glyphs, got {other:?}"),
    }
}

#[test]
fn a_long_line_is_shaped_once_per_request() {
    // The 4C greedy loop shapes every candidate (one more word each), so a line of k words
    // costs k + 1 shapes; the memo makes every later ask of the same request free.
    let (bytes, refs) = setup();
    let m = Measurer::new(bytes.clone());
    let all = words(600);
    let r = req(&refs, &all, Some(12_000.0));
    let l = layout(&m, &r);
    assert!(l.lines.len() >= 2 && !l.overflow, "{:?}", l.lines);
    let shapes = m.work().shapes;
    assert_eq!(
        shapes,
        (all.len() + l.lines.len() - 1) as u64,
        "k + 1 a line, k on the last"
    );
    for _ in 0..3 {
        assert_eq!(layout(&m, &r), l);
    }
    assert_eq!((m.work().shapes, m.work().memo_hits), (shapes, 3));
    // Each line is the longest run that fits: alone it fits on one line, with the next word
    // it does not.
    let check = Measurer::new(bytes);
    for line in &l.lines {
        let (a, b) = (line.first_word as usize, line.end_word as usize);
        let alone = layout(&check, &req(&refs, &all[a..b], r.max_width));
        assert_eq!(alone.lines.len(), 1, "words {a}..{b} fit one line");
        assert_eq!((alone.lines[0].x, alone.width), (line.x, line.width));
        if b < all.len() {
            let more = layout(&check, &req(&refs, &all[a..=b], r.max_width));
            assert_eq!(more.lines.len(), 2, "words {a}..={b} do not fit one line");
        }
    }
}

#[test]
fn many_lines_cost_shapes_linear_in_the_words() {
    // Without `max_lines` every line is laid out, at a cost linear in the words: short lines
    // grow one word at a time, so each word is shaped about once per line it ends.
    let (bytes, refs) = setup();
    let all = words(3000);
    let mut r = req(&refs, &all, Some(400.0));
    let m = Measurer::new(bytes.clone());
    let full = layout(&m, &r);
    assert!(full.lines.len() >= 400, "{} lines", full.lines.len());
    let shapes = m.work().shapes;
    assert!(
        shapes <= (all.len() + full.lines.len()) as u64,
        "{shapes} shapes for {} words on {} lines",
        all.len(),
        full.lines.len()
    );
    r.max_lines = Some(2);
    let capped = layout(&m, &r);
    assert!(capped.overflow && !full.overflow);
    // Laid out to `max_lines + 1` only (RENDER-4a, #225): the full layout's first three lines,
    // the rest of the words unplaced on line 3 (one past the last) with zero boxes.
    assert_eq!(capped.lines, full.lines[..3]);
    let end = capped.lines[2].end_word as usize;
    assert_eq!(capped.words[..end], full.words[..end]);
    assert!(
        capped.words[end..]
            .iter()
            .all(|w| (w.line, w.x, w.width) == (3, 0, 0))
    );
    assert_eq!(capped.height, 3 * capped.lines[0].height);
    assert_eq!(
        capped.width,
        full.lines[..3].iter().map(|l| l.width).max().unwrap()
    );
    // And costs the shapes of those lines alone.
    let fresh = Measurer::new(bytes);
    let again = layout(&fresh, &r);
    assert_eq!(again, capped);
    assert!(
        fresh.work().shapes <= (end + 3) as u64,
        "{} shapes for {end} words on 3 lines",
        fresh.work().shapes
    );
    // `shape` stops where `measure` does: the unplaced words have no glyphs.
    let glyphs = shaped(&fresh, &r);
    assert!(glyphs.words[end..].iter().all(|w| w.glyphs.is_empty()));
    assert!(glyphs.words[..end].iter().any(|w| !w.glyphs.is_empty()));
}

#[test]
fn a_repeated_request_is_answered_from_the_memo() {
    let (bytes, refs) = setup();
    let m = Measurer::new(bytes.clone());
    let r = req(&refs, &words(40), Some(600.0));
    let first = layout(&m, &r);
    assert_eq!((m.work().passes, m.work().memo_hits), (1, 0));
    assert_eq!(layout(&m, &r), first);
    assert_eq!((m.work().passes, m.work().memo_hits), (1, 1));
    // A layout does not keep glyphs: the first `shape` runs a pass, the next does not.
    let glyphs = shaped(&m, &r);
    assert_eq!((m.work().passes, m.work().memo_hits), (2, 1));
    assert_eq!(shaped(&m, &r), glyphs);
    assert_eq!(layout(&m, &r), first);
    assert_eq!((m.work().passes, m.work().memo_hits), (2, 3));
    // The memo's answers are a fresh measurer's.
    let fresh = Measurer::new(bytes);
    assert_eq!(layout(&fresh, &r), first);
    assert_eq!(shaped(&fresh, &r), glyphs);
    // Any change to the request is another request.
    let mut other = r.clone();
    other.style.letter_spacing = 0.01;
    layout(&m, &other);
    other = r.clone();
    other.max_lines = Some(1);
    layout(&m, &other);
    assert_eq!(m.work().passes, 4);
}

#[test]
fn the_memo_is_bounded() {
    let (bytes, refs) = setup();
    let m = Measurer::new(bytes);
    let n = fin_text::MEMO_ENTRIES;
    let reqs: Vec<TextRequest> = (0..=n)
        .map(|i| req(&refs, &[format!("a{i}")], None))
        .collect();
    for r in &reqs {
        layout(&m, r);
    }
    // The least recently used entry is gone, the most recent kept.
    layout(&m, &reqs[n]);
    assert_eq!(m.work().memo_hits, 1);
    layout(&m, &reqs[0]);
    assert_eq!(m.work().passes, n as u64 + 2);
    // A text past the memo's budget is never kept.
    // Empty words are charged too (their `String`s and boxes): past the budget, not kept.
    let long = vec![String::new(); fin_text::MEMO_BYTES / std::mem::size_of::<String>() + 1];
    let big = req(&refs, &long, None);
    layout(&m, &big);
    layout(&m, &big);
    assert_eq!(m.work().passes, n as u64 + 4);
}

#[test]
fn unavailable_answers_are_not_memoised() {
    let (_, refs) = setup();
    let m = Measurer::new(Arc::new(MapBytes::default()));
    let r = req(&refs, &words(3), None);
    for _ in 0..2 {
        assert!(matches!(
            m.measure(&r).unwrap(),
            Measured::Unavailable { .. }
        ));
    }
    assert_eq!(m.work().memo_hits, 0);
}

//! The SVG text bound with pinned faces (6D Decision 13, #130): `sanitise_for` refuses text
//! whose layout with the faces would take more than `MAX_TEXT_MEMORY` (each character 1,000 B or
//! 16 B per outline point of its glyph, each chunk start and each element in a text 2.9 KB more)
//! before anything is shaped, and the bound is never less than what usvg then allocates (a
//! counting allocator: this file is its own test binary). `FIN_SVG_MEASURE_FONT` (a font file)
//! and `FIN_SVG_MEASURE_FAMILY` (its family) measure a real font too (no font file is committed;
//! `faces.rs` has the numbers DejaVu Sans gave).
#![cfg(feature = "svg")]

use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fin_core::{FontFormat, FontPin, FontSource};
use fin_graphics::svg::{self, Faces};
use fin_testfonts::{COMPLEX_CHAR, COMPLEX_POINTS};
use fin_text::FontBytes;
use sha2::{Digest, Sha256};

/// Live and peak heap bytes of this test binary.
struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every call is forwarded to `System` unchanged; the counters are only arithmetic.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        if !p.is_null() {
            let now = LIVE.fetch_add(l.size(), Ordering::Relaxed) + l.size();
            PEAK.fetch_max(now, Ordering::Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) };
        LIVE.fetch_sub(l.size(), Ordering::Relaxed);
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

/// The tests run one at a time, so the measurement's counters see its allocations alone.
static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
struct Bytes(HashMap<String, Arc<[u8]>>);

impl FontBytes for Bytes {
    fn get(&self, sha256: &str) -> Option<Arc<[u8]>> {
        self.0.get(sha256).cloned()
    }
}

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn pin(family: &str, bytes: &[u8]) -> FontPin {
    FontPin {
        family: family.into(),
        weight: 400,
        italic: false,
        face: 0,
        sha256: sha(bytes),
        size: bytes.len() as u64,
        format: FontFormat::Ttf,
        scripts: vec!["Latn".into()],
        source: FontSource::Asset { asset: "f".into() },
    }
}

/// `TestComplex` pinned (and its bytes there).
fn complex() -> (Bytes, Vec<FontPin>) {
    let font = fin_testfonts::test_complex();
    let mut bytes = Bytes::default();
    bytes.0.insert(sha(&font), font.clone().into());
    (bytes, vec![pin("TestComplex", &font)])
}

fn doc(body: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="400" height="100" font-family="TestComplex">{body}</svg>"#
    )
}

fn text(chars: &str) -> String {
    doc(&format!(
        r#"<text id="t" y="50" font-size="20">{chars}</text>"#
    ))
}

/// 1,000 `<text>`s of 198 `c`s (199,000 weighted characters), in chunks short enough for the
/// shaping bound.
fn lines(c: char) -> String {
    let line = c.to_string().repeat(198);
    doc(&format!(r#"<text y="50">{line}</text>"#).repeat(1000))
}

/// `n` characters `a`, each at an `x` of its own (`n` chunks).
fn positioned(n: usize) -> String {
    let xs: Vec<String> = (0..n).map(|i| i.to_string()).collect();
    doc(&format!(
        r#"<text y="50" x="{}">{}</text>"#,
        xs.join(" "),
        "a".repeat(n)
    ))
}

fn refused_for_text(svg: &str, faces: &Faces) {
    let e = svg::sanitise_for(svg, faces).unwrap_err();
    assert_eq!(e.code, "SVG_UNSAFE", "{e:?}");
    let reason = e.details["reason"].as_str().unwrap();
    assert!(
        reason.contains("to lay out with the pinned faces"),
        "{reason}"
    );
}

#[test]
fn glyph_points_are_the_outline_usvg_keeps() {
    let _serial = serial();
    let (bytes, pins) = complex();
    let faces = Faces::new(&bytes, &pins);
    assert_eq!(faces.len(), 1);
    // The star: one move and a line to every other point (and the closing line).
    let star = faces.glyph_points(COMPLEX_CHAR);
    assert!(
        (COMPLEX_POINTS as u32..=COMPLEX_POINTS as u32 + 1).contains(&star),
        "{star}"
    );
    // A rectangle; a character the face has no glyph for costs its `.notdef` (a rectangle).
    let a = faces.glyph_points('a');
    assert!((4..=5).contains(&a), "{a}");
    assert_eq!(faces.glyph_points('ж'), a);
    assert_eq!(faces.char_bytes('a'), Some(1_000));
    assert_eq!(faces.char_bytes(COMPLEX_CHAR), Some(16 * u64::from(star)));
    // No faces: nothing is laid out, nothing is charged.
    assert!(Faces::none().is_empty());
    assert_eq!(Faces::none().char_bytes('a'), None);
    // A pin whose bytes are not there is no face.
    assert!(Faces::new(&bytes, &[pin("Gone", b"no such bytes")]).is_empty());
}

#[test]
fn text_past_the_bound_is_refused_before_shaping() {
    let _serial = serial();
    let (bytes, pins) = complex();
    let faces = Faces::new(&bytes, &pins);
    let none = Faces::none();
    // The issue's three inputs, within the face-independent bounds (200,000 weighted
    // characters, the shaping steps): 198,000 plain characters are admitted (204 MB) ...
    let plain = lines('a');
    let facts = svg::sanitise_for(&plain, &faces).unwrap();
    assert_eq!(facts.text_bytes, 198_000 * 1_000 + 1_000 * 2 * 2_900);
    // ... 99,990 positioned ones (199,981 weighted) are not: each starts a chunk (390 MB) ...
    let at = positioned(99_990);
    svg::sanitise(&at).unwrap();
    svg::sanitise_for(&at, &none).unwrap();
    refused_for_text(&at, &faces);
    // ... nor are 198,000 of a 1,000-point glyph (3.2 GB), though 16,000 are (256 MB).
    let many = lines(COMPLEX_CHAR);
    svg::sanitise(&many).unwrap();
    svg::sanitise_for(&many, &none).unwrap();
    refused_for_text(&many, &faces);
    let some = text(&COMPLEX_CHAR.to_string().repeat(16_000));
    svg::sanitise_for(&some, &faces).unwrap();
    // A `<use>` lays its text out again: one more copy of those 16,000 passes the bound.
    let used = doc(&format!(
        r##"<defs><text id="t" y="50">{}</text></defs><use href="#t"/>"##,
        COMPLEX_CHAR.to_string().repeat(16_000)
    ));
    refused_for_text(&used, &faces);
    // So does a `tref`, which lays out its target's text: 8,000 (128 MB) twice more.
    let tref = doc(&format!(
        r##"<defs><text id="t" y="50">{}</text></defs><text y="80"><tref href="#t"/></text><text y="90"><tref href="#t"/></text>"##,
        COMPLEX_CHAR.to_string().repeat(8_000)
    ));
    refused_for_text(&tref, &faces);
    // Each element in a text is charged as a chunk too: 40,000 positioned one-character
    // `tspan`s (120,001 weighted) are 272 MB, though their characters and chunks alone are 156.
    let spans: String = (0..40_000)
        .map(|i| format!(r#"<tspan x="{i}">a</tspan>"#))
        .collect();
    let spans = doc(&format!(r#"<text y="50">{spans}</text>"#));
    svg::sanitise(&spans).unwrap();
    refused_for_text(&spans, &faces);
}

/// The heap peak of converting `svg` with `faces`, over what it was before (bytes).
fn peak_of(svg: &str, faces: &Faces) -> usize {
    let before = LIVE.load(Ordering::Relaxed);
    PEAK.store(before, Ordering::Relaxed);
    let converted =
        svg::on_convert_stack(|| svg::convert_with(svg.as_bytes(), faces).map(|c| c.tree));
    let peak = PEAK.load(Ordering::Relaxed);
    drop(converted);
    peak - before
}

/// The texts the measurement converts, each of `n` characters of `c` (`family`'s).
fn measured(family: &str, c: char, n: usize) -> Vec<String> {
    let run = c.to_string().repeat(n);
    let xs: Vec<String> = (0..n).map(|i| i.to_string()).collect();
    let xs = xs.join(" ");
    let each = |f: &dyn Fn(usize) -> String| (0..n).map(f).collect::<String>();
    [
        // Plain; positioned (a chunk each); a `tspan` each; a positioned `tspan` each; a
        // `<text>` each.
        format!(r#"<text y="50">{run}</text>"#),
        format!(r#"<text y="50" x="{xs}">{run}</text>"#),
        format!(r#"<text y="50">{}</text>"#, each(&|_| format!("<tspan>{c}</tspan>"))),
        format!(
            r#"<text y="50">{}</text>"#,
            each(&|i| format!(r#"<tspan x="{i}">{c}</tspan>"#))
        ),
        each(&|i| format!(r#"<text x="{i}" y="50">{c}</text>"#)),
    ]
    .map(|body| {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="400" height="100" font-family="{family}">{body}</svg>"#
        )
    })
    .into()
}

/// The bound against usvg's own heap peak (over the same conversion without faces), for plain,
/// positioned and spanned text of a 4-point and a 1,000-point glyph (and of a real font's when
/// `FIN_SVG_MEASURE_FONT` names one).
#[test]
fn the_bound_is_never_less_than_usvg_allocates() {
    let _serial = serial();
    let (bytes, pins) = complex();
    let mut sets = vec![(
        "TestComplex".to_string(),
        Faces::new(&bytes, &pins),
        vec!['a', COMPLEX_CHAR],
    )];
    // A real font, by path (`scripts/clippy-allow.json`: tests read fixtures by path).
    #[allow(clippy::disallowed_methods)]
    if let (Ok(path), Ok(family)) = (
        std::env::var("FIN_SVG_MEASURE_FONT"),
        std::env::var("FIN_SVG_MEASURE_FAMILY"),
    ) {
        let font = std::fs::read(path).unwrap();
        let mut b = Bytes::default();
        b.0.insert(sha(&font), font.clone().into());
        let faces = Faces::new(&b, &[pin(&family, &font)]);
        sets.push((
            family,
            faces,
            vec!['a', 'W', '@', '§', '♞', '✈', '❄', '☃', '⚙'],
        ));
    }
    let none = Faces::none();
    let n = 1_000;
    for (family, faces, chars) in &sets {
        for &c in chars {
            for svg in measured(family, c, n) {
                let with = peak_of(&svg, faces);
                let without = peak_of(&svg, &none);
                let spent = with.saturating_sub(without) as u64;
                let charged = svg::sanitise_for(&svg, faces).unwrap().text_bytes;
                assert_eq!(svg::sanitise_for(&svg, &none).unwrap().text_bytes, 0);
                assert!(
                    charged >= spent,
                    "{family} {c} ({} points), {}: charged {charged} B, usvg took {spent} B",
                    faces.glyph_points(c),
                    &svg[svg.len().saturating_sub(60)..]
                );
            }
        }
    }
}

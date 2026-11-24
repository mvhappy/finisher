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

/// A path of `vertices` vertices (`M` and `L`s), stroked, its markers `markers`.
fn marked_path(vertices: usize, markers: &str) -> String {
    let to: String = (1..vertices).map(|i| format!(" L{} 50", i * 5)).collect();
    format!(r#"<path d="M0 50{to}" stroke="black" {markers}/>"#)
}

/// A marker whose content is `text` (its id `m`).
fn marker(text: &str) -> String {
    format!(
        r#"<defs><marker id="m" markerWidth="10" markerHeight="10" overflow="visible"><text y="5" font-size="4">{text}</text></marker></defs>"#
    )
}

/// usvg converts a marker's content again at each vertex it is drawn at (a `marker-mid` at
/// every vertex but the ends): its text is charged once per placement, so 1,000 characters of
/// a 1,000-point glyph (16 MB once) as the mid marker of a 40-vertex path (608 MB) are refused
/// before shaping, while the same marker at a path's start (once) passes, as does a mid marker
/// on a 10-vertex path (128 MB). A marker on a shape whose vertices are not counted (a circle:
/// its arcs' subdivision depends on its resolved radius) is refused when it holds text.
#[test]
fn marker_text_is_charged_per_placement() {
    let _serial = serial();
    let (bytes, pins) = complex();
    let faces = Faces::new(&bytes, &pins);
    let text = COMPLEX_CHAR.to_string().repeat(1_000);
    let mid = doc(&(marker(&text) + &marked_path(40, r##"marker-mid="url(#m)""##)));
    svg::sanitise(&mid).unwrap();
    refused_for_text(&mid, &faces);
    // Inherited from a group, and set by the `marker` shorthand of a rule: charged the same.
    let grouped = doc(&format!(
        r##"{}<g marker-mid="url(#m)">{}</g>"##,
        marker(&text),
        marked_path(40, "")
    ));
    refused_for_text(&grouped, &faces);
    let ruled = doc(&format!(
        r##"<style>path {{ marker: url(#m) }}</style>{}{}"##,
        marker(&text),
        marked_path(40, "")
    ));
    refused_for_text(&ruled, &faces);
    // The marker's own text (in `defs`) is charged once whatever draws it.
    let bytes_of = |svg: &str| svg::sanitise_for(svg, &faces).unwrap().text_bytes;
    let unmarked = bytes_of(&doc(&(marker(&text) + &marked_path(40, ""))));
    let start = bytes_of(&doc(
        &(marker(&text) + &marked_path(40, r##"marker-start="url(#m)""##))
    ));
    assert_eq!(start, 2 * unmarked);
    let few = bytes_of(&doc(
        &(marker(&text) + &marked_path(10, r##"marker-mid="url(#m)""##))
    ));
    assert_eq!(few, (1 + 8) * unmarked);
    // A circle's mid markers: refused with text, not without.
    let circle = |content: &str| {
        doc(&format!(
            r##"<defs><marker id="m" overflow="visible">{content}</marker></defs><circle r="10" cx="20" cy="20" stroke="black" marker-mid="url(#m)"/>"##
        ))
    };
    let e = svg::sanitise_for(&circle(r#"<text y="5">a</text>"#), &faces).unwrap_err();
    assert_eq!(e.code, "SVG_UNSAFE", "{e:?}");
    svg::sanitise_for(&circle(r#"<rect width="2" height="2"/>"#), &faces).unwrap();
}

/// The `marker-mid` placements charged are the ones usvg draws (#130 re-review, R1): a path's
/// segments as tiny-skia's path builder keeps them (a move after a move replaces it, a close
/// after a close is dropped, a close is no placement), arcs as the cubics kurbo makes of them.
#[test]
fn mid_marker_placements_are_the_ones_usvg_draws() {
    let _serial = serial();
    let (bytes, pins) = complex();
    let faces = Faces::new(&bytes, &pins);
    // The marker draws a filled square (what usvg's tree shows per placement) and a character.
    let marked = |d: &str, mid: bool| {
        let set = if mid { r##"marker-mid="url(#m)""## } else { "" };
        doc(&format!(
            r##"<defs><marker id="m" overflow="visible"><rect width="1" height="1"/><text y="5">a</text></marker></defs><path d="{d}" fill="none" stroke="black" {set}/>"##
        ))
    };
    fn filled(g: &usvg::Group) -> usize {
        g.children()
            .iter()
            .map(|n| match n {
                usvg::Node::Group(g) => filled(g),
                usvg::Node::Path(p) => usize::from(p.fill().is_some()),
                _ => 0,
            })
            .sum()
    }
    for d in [
        "M0 0 L10 0 L10 10 Z",
        "M0 0 L10 0 L10 10 Z L20 20",
        "M0 0 L10 0 Z Z M5 5 L6 6",
        "M0 0 M1 1 L2 2 L3 3",
        "m0 0 l10 0 z l5 5 z m3 3 l1 1",
        "M0 0 A5 5 0 1 0 10 0 L20 0",
        "M0 0 a5 5 0 0 1 10 0 a5 5 0 0 1 -10 0 a5 3 30 1 1 7 7 l1 1",
        "M0 0 A0 5 0 0 1 10 0 L5 5",
        "M0 0 Q5 5 10 0 T20 0 S30 5 40 0 H50 V10 h5 v5 Z",
        "M0 0 A1000000 1000000 0 1 0 1 0 L2 2",
        "M0 0 L10 0 L10 10 L20 20 # 5 5",
    ] {
        let tree = usvg::Tree::from_str(&marked(d, true), &usvg::Options::default()).unwrap();
        let drawn = filled(tree.root()) as u64;
        let once = svg::sanitise_for(&marked(d, false), &faces)
            .unwrap()
            .text_bytes;
        let all = svg::sanitise_for(&marked(d, true), &faces)
            .unwrap()
            .text_bytes;
        assert_eq!(all % once, 0, "{d}");
        assert_eq!(all / once - 1, drawn, "{d}");
    }
}

/// The pre-pass's own heap peak for `svg` with `faces`, over what it was before (bytes).
fn prepass_peak(svg: &str, faces: &Faces) -> usize {
    let before = LIVE.load(Ordering::Relaxed);
    PEAK.store(before, Ordering::Relaxed);
    let verdict = svg::sanitise_for(svg, faces).map(|s| s.text_bytes);
    let peak = PEAK.load(Ordering::Relaxed);
    drop(verdict);
    peak - before
}

/// Counting `marker-mid` placements expands no arc (#130 re-review, R1): a path no mid marker
/// is drawn on (here in `defs`, unused) is not read, and where one is drawn an arc's cubics are
/// counted, never built (svgtypes builds every cubic of an arc before it yields the first),
/// within a budget: past it the path's placements are not counted, so text there is refused.
#[test]
fn mid_marker_counting_expands_no_arc() {
    let _serial = serial();
    let (bytes, pins) = complex();
    let faces = Faces::new(&bytes, &pins);
    let unused = |r: &str| {
        doc(&format!(
            r##"{}{}<defs><path d="M0 0 A{r} {r} 0 1 1 {r} {r}"/></defs>"##,
            marker("a"),
            marked_path(10, r##"marker-mid="url(#m)""##)
        ))
    };
    let small = prepass_peak(&unused("1"), &faces);
    let huge = prepass_peak(&unused("1e24"), &faces);
    assert!(huge < small + (64 << 10), "{small} B, then {huge} B");
    svg::sanitise_for(&unused("1e300"), &faces).unwrap();
    // Drawn on: counted without building its cubics (about 11,000 here) ...
    let used = |r: &str| {
        doc(&format!(
            r##"{}<path d="M0 0 A{r} {r} 0 1 1 {r} {r}" stroke="black" marker-mid="url(#m)"/>"##,
            marker("a")
        ))
    };
    let small = prepass_peak(&used("1"), &faces);
    let huge = prepass_peak(&used("1e24"), &faces);
    assert!(huge < small + (64 << 10), "{small} B, then {huge} B");
    // ... and past the budget (about 350,000 cubics, which took svgtypes minutes) refused at
    // once. A radius kurbo's subdivision overflows on makes no cubic (nothing drawn), as usvg.
    let started = std::time::Instant::now();
    let e = svg::sanitise_for(&used("1e33"), &faces).unwrap_err();
    assert_eq!(e.code, "SVG_UNSAFE", "{e:?}");
    let once = svg::sanitise_for(&used("1"), &faces).unwrap().text_bytes;
    let none = svg::sanitise_for(&used("1e300"), &faces)
        .unwrap()
        .text_bytes;
    assert!(none < once, "{none} B, {once} B with a small arc");
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
}

/// A `marker-mid` set on a group is drawn on the shapes usvg draws below it, never on what a
/// `<defs>` (or another container usvg does not draw in place) holds unless it is referenced
/// (#584): an unused circle there, whose mid placements are not counted, and an unused arc past
/// the cubic budget leave the verdict and the charge as without them, as do an unused `<symbol>`,
/// `<pattern>` or `<marker>`. A used one is charged: a `<use>` copy (of a definition or a
/// `<symbol>`), a referenced mask's, pattern's or marker's content (inheriting the group's
/// `marker-mid`), and what a nested `<svg>` holds.
#[test]
fn mid_markers_skip_unused_definitions() {
    let _serial = serial();
    let (bytes, pins) = complex();
    let faces = Faces::new(&bytes, &pins);
    let grouped = |inner: &str| {
        doc(&format!(
            r##"{}<g marker-mid="url(#m)">{}{inner}</g>"##,
            marker("a"),
            marked_path(10, "")
        ))
    };
    let bytes_of = |svg: &str| svg::sanitise_for(svg, &faces).unwrap().text_bytes;
    let plain = bytes_of(&grouped(""));
    for unused in [
        r#"<defs><circle id="c" r="10"/></defs>"#,
        r#"<defs><g><path d="M0 0 A1e33 1e33 0 1 1 1e33 1e33"/></g></defs>"#,
        r#"<mask id="k"><circle r="10"/></mask>"#,
        r##"<defs><g marker-mid="url(#m)"><circle r="10"/></g></defs>"##,
        r#"<symbol id="s"><circle r="10"/></symbol>"#,
        r#"<defs><pattern id="p" width="5" height="5"><circle r="10"/></pattern></defs>"#,
        r#"<defs><marker id="u"><circle r="10"/></marker></defs>"#,
    ] {
        assert_eq!(bytes_of(&grouped(unused)), plain, "{unused}");
    }
    for used in [
        r##"<defs><circle id="c" r="10"/></defs><use href="#c"/>"##,
        r##"<defs><mask id="k"><circle r="10"/></mask></defs><rect width="5" height="5" mask="url(#k)"/>"##,
        r##"<symbol id="s"><circle r="10"/></symbol><use href="#s"/>"##,
        r##"<defs><pattern id="p" width="5" height="5"><circle r="10"/></pattern></defs><rect width="5" height="5" fill="url(#p)"/>"##,
        r##"<defs><marker id="u"><circle r="10"/></marker></defs><path d="M0 0 L5 5" marker-end="url(#u)"/>"##,
        // A nested `<svg>` is drawn in place: what it holds is charged.
        r#"<svg width="20" height="20"><circle r="10"/></svg>"#,
    ] {
        let e = svg::sanitise_for(&grouped(used), &faces).unwrap_err();
        assert_eq!(e.code, "SVG_UNSAFE", "{used}: {e:?}");
    }
}

/// usvg keeps every `font-variation-settings` entry (duplicates too) and copies the list into
/// each text chunk and span it lays out: 40,000 positioned characters under one list of 1,000
/// entries copy it 40,000 times. Such a list is refused before anything is laid out.
#[test]
fn long_font_variation_settings_are_refused() {
    let _serial = serial();
    let (bytes, pins) = complex();
    let faces = Faces::new(&bytes, &pins);
    let list = vec![r#""wght" 400"#; 1_000].join(", ");
    let xs: Vec<String> = (0..40_000).map(|i| i.to_string()).collect();
    let hostile = doc(&format!(
        r#"<text y="50" x="{}" font-variation-settings='{list}'>{}</text>"#,
        xs.join(" "),
        "a".repeat(40_000)
    ));
    // Refused by the variation cap, not the text bound (with or without faces).
    let capped = |e: fin_core::CoreError| {
        assert_eq!(e.code, "SVG_UNSAFE", "{e:?}");
        let reason = e.details["reason"].as_str().unwrap().to_string();
        assert!(
            reason.contains("font-variation-settings list has 1000 entries"),
            "{reason}"
        );
    };
    for faces in [&faces, &Faces::none()] {
        capped(svg::sanitise_for(&hostile, faces).unwrap_err());
    }
    // In a `style` attribute or a style sheet too.
    let styled = doc(&format!(
        r#"<text y="50" style='font-variation-settings: {list}'>a</text>"#
    ));
    capped(svg::sanitise(&styled).unwrap_err());
    let sheet = doc(&format!(
        r#"<style>text {{ font-variation-settings: {list} }}</style><text y="50">a</text>"#
    ));
    capped(svg::sanitise(&sheet).unwrap_err());
    // 16 entries pass.
    let sixteen = vec![r#""wght" 400"#; 16].join(", ");
    svg::sanitise(&doc(&format!(
        r#"<text y="50" font-variation-settings='{sixteen}'>a</text>"#
    )))
    .unwrap();
}

/// What the bound charges for marker text per placement and for text under a 16-entry
/// `font-variation-settings` list is never less than usvg then allocates (the heap peak over the
/// same conversion without faces).
#[test]
fn marker_and_variation_charges_cover_usvg() {
    let _serial = serial();
    let (bytes, pins) = complex();
    let faces = Faces::new(&bytes, &pins);
    let none = Faces::none();
    let sixteen = vec![r#""wght" 400"#; 16].join(", ");
    let xs: Vec<String> = (0..1_000).map(|i| i.to_string()).collect();
    let cases = [
        doc(&(marker(&COMPLEX_CHAR.to_string().repeat(100))
            + &marked_path(40, r##"marker-mid="url(#m)""##))),
        doc(&format!(
            r#"<text y="50" x="{}" font-variation-settings='{sixteen}'>{}</text>"#,
            xs.join(" "),
            COMPLEX_CHAR.to_string().repeat(1_000)
        )),
        doc(&format!(
            r#"<text y="50" font-variation-settings='{sixteen}'>{}</text>"#,
            (0..1_000)
                .map(|i| format!(r#"<tspan x="{i}">a</tspan>"#))
                .collect::<String>()
        )),
    ];
    for svg in cases {
        let spent = peak_of(&svg, &faces).saturating_sub(peak_of(&svg, &none)) as u64;
        let charged = svg::sanitise_for(&svg, &faces).unwrap().text_bytes;
        assert!(
            charged >= spent,
            "charged {charged} B, usvg took {spent} B: {}",
            &svg[svg.len().saturating_sub(80)..]
        );
    }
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

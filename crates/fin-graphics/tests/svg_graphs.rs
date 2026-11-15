//! Random reference graphs against the SVG sanitiser (6D Task 14 re-review): documents built
//! from the review's generators (patterns, masks, clip paths, filters with `feImage`, gradient
//! `href` templates, `<use>`, markers, text with `tref`), with duplicate ids, `xml:id`s, ids
//! wrapped in white space (`&#9;`, `&#10;`, `&#13;`), style-sheet edges (class, descendant,
//! child, attribute and `:first-child` selectors) and `style` ones, paint inherited from a
//! `<g>` around a referenced element, nesting and cycles of length 1 to 6 (6D Task 14
//! re-review S3). For each, the sanitiser either refuses it or
//! `fin-graphics` converts and renders it **on a 2 MiB thread** (a debug build: the smallest
//! stack measured) within a time limit, so an overflow aborts and a hang fails the test. (Moved
//! from fin-workers: only fin-probe's pre-pass and fin-graphics' conversion are under test.)
#![cfg(not(target_family = "wasm"))]

use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use fin_media::Size;

const CASES: u64 = 3000;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
}

const KINDS: [&str; 8] = [
    "pattern",
    "mask",
    "clipPath",
    "filter",
    "linearGradient",
    "g",
    "marker",
    "text",
];

/// White space an id may carry (as character references: usvg keeps it, svgtypes ends an IRI
/// at a space only).
const WS: [&str; 3] = ["&#9;", "&#10;", "&#13;"];

/// How an element of `kind` is referenced from a shape: the property, or `None` (by `href`).
fn property(kind: &str) -> Option<&'static str> {
    match kind {
        "pattern" | "linearGradient" => Some("fill"),
        "mask" => Some("mask"),
        "clipPath" => Some("clip-path"),
        "filter" => Some("filter"),
        "marker" => Some("marker-start"),
        _ => None,
    }
}

/// One random document.
fn document(r: &mut Rng) -> String {
    let many = r.chance(20);
    let n = 1 + r.below(if many { 150 } else { 8 }) as usize;
    let kinds: Vec<&str> = (0..n)
        .map(|_| KINDS[r.below(KINDS.len() as u64) as usize])
        .collect();
    // Ids: mostly own, sometimes another's (a duplicate), sometimes as `xml:id`.
    let ids: Vec<usize> = (0..n)
        .map(|i| {
            if i > 0 && r.chance(6) {
                r.below(i as u64) as usize
            } else {
                i
            }
        })
        .collect();
    // Each id's white space: none mostly, else before or after it.
    let ws: Vec<(&str, &str)> = (0..n)
        .map(|_| match r.below(20) {
            0 => (WS[r.below(3) as usize], ""),
            1 | 2 => ("", WS[r.below(3) as usize]),
            _ => ("", ""),
        })
        .collect();
    let name = |k: usize| format!("{}e{k}{}", ws[k].0, ws[k].1);
    let (mut css, mut body) = (String::new(), String::new());
    let classes = std::cell::Cell::new(0u32);
    let class = || {
        classes.set(classes.get() + 1);
        classes.get()
    };
    // A reference from a new shape to element `t`: by attribute, `style`, a sheet rule (class,
    // descendant, child, attribute or `:first-child` selector) or href; now and then without the
    // id's white space (usvg then misses it; the sanitiser may not).
    let reference = |r: &mut Rng, t: usize, css: &mut String| -> String {
        let id = if r.chance(90) {
            name(ids[t])
        } else {
            format!("e{}", ids[t])
        };
        match property(kinds[t]) {
            None if kinds[t] == "text" && r.chance(50) => {
                format!(r##"<text font-family="X">t<tref href="#{id}"/></text>"##)
            }
            None => format!(r##"<use href="#{id}"/>"##),
            Some(prop) => match r.below(3) {
                0 => format!(r#"<path d="M0 0L5 5" {prop}="url(#{id})"/>"#),
                1 => format!(r#"<path d="M0 0L5 5" style="{prop}:url(#{id})"/>"#),
                _ => {
                    let c = class();
                    let (sel, attr) = match r.below(6) {
                        0 => (format!(".c{c}"), format!(r#"class="c{c}""#)),
                        1 => (format!("svg .c{c}"), format!(r#"class="c{c}""#)),
                        2 => (format!("* > .c{c}"), format!(r#"class="c{c}""#)),
                        3 => (format!("g .c{c}"), format!(r#"class="c{c}""#)),
                        4 => (format!(".c{c}:first-child"), format!(r#"class="c{c}""#)),
                        _ => (format!("[data-r=\"{c}\"]"), format!(r#"data-r="{c}""#)),
                    };
                    css.push_str(&format!("{sel}{{{prop}:url(#{id})}}"));
                    format!(r#"<path d="M0 0L5 5" {attr}/>"#)
                }
            },
        }
    };
    // A planted cycle of 1 to 6 elements, now and then.
    let planted = r.chance(20);
    let cycle = planted.then(|| 1 + r.below(6.min(n as u64)) as usize);
    for i in 0..n {
        let kind = kinds[i];
        let idattr = if r.chance(10) { "xml:id" } else { "id" };
        let deep = r.chance(10);
        let depth = if deep { r.below(120) } else { r.below(6) } as usize;
        let mut inner = String::new();
        let targets = r.below(3);
        for _ in 0..targets {
            // Mostly forward (a DAG, so the depth bound decides), now and then anywhere.
            let t = if i + 1 < n && r.chance(97) {
                i + 1 + r.below((n - i - 1) as u64) as usize
            } else {
                r.below(n as u64) as usize
            };
            inner.push_str(&reference(r, t, &mut css));
        }
        if let Some(len) = cycle
            && i < len
        {
            inner.push_str(&reference(r, (i + 1) % len, &mut css));
        }
        // An unpainted shape, which takes its paint from the nearest ancestor that sets one.
        if r.chance(50) {
            inner.push_str(r#"<rect width="1" height="1"/>"#);
        }
        let wrapped = format!("{}{inner}{}", "<g>".repeat(depth), "</g>".repeat(depth));
        let id = name(ids[i]);
        let el = match kind {
            "pattern" => format!(
                r#"<pattern {idattr}="e{}" width="4" height="4" patternUnits="userSpaceOnUse">{wrapped}</pattern>"#,
                ids[i]
            ),
            "filter" => {
                // `feImage` references an element by href; the shapes go beside it.
                let t = if i + 1 < n {
                    i + 1 + r.below((n - i - 1) as u64) as usize
                } else {
                    i
                };
                body.push_str(&format!("<g>{wrapped}</g>"));
                format!(
                    r##"<filter {idattr}="{id}"><feImage href="#{}"/></filter>"##,
                    name(ids[t])
                )
            }
            "linearGradient" => {
                let href = if r.chance(60) {
                    let t = if i + 1 < n && r.chance(95) {
                        i + 1 + r.below((n - i - 1) as u64) as usize
                    } else {
                        r.below(n as u64) as usize
                    };
                    format!(r##" href="#{}""##, name(ids[t]))
                } else {
                    String::new()
                };
                body.push_str(&format!("<g>{wrapped}</g>"));
                let stops = if r.chance(50) {
                    r##"<stop offset="0" stop-color="#f00"/>"##
                } else {
                    ""
                };
                format!(r#"<linearGradient {idattr}="{id}"{href}>{stops}</linearGradient>"#)
            }
            "text" => {
                // Text, sometimes positioned, with spans and a `tref` of another element.
                body.push_str(&format!("<g>{wrapped}</g>"));
                let x = if r.chance(30) { r#" x="1 2 3 4""# } else { "" };
                let tref = if r.chance(40) {
                    format!(
                        r##"<tref href="#{}"/>"##,
                        name(ids[r.below(n as u64) as usize])
                    )
                } else {
                    String::new()
                };
                format!(
                    r#"<text {idattr}="{id}" font-family="X"{x}>ab<tspan>cd</tspan>{tref}<title>ef</title></text>"#
                )
            }
            "marker" => format!(r#"<marker {idattr}="{id}">{wrapped}</marker>"#),
            other => format!(r#"<{other} {idattr}="{id}">{wrapped}</{other}>"#),
        };
        // Now and then a `<g>` around it sets a paint (by attribute, `style` or class) that
        // its content inherits: an edge from inside the element to outside it.
        let el = if r.chance(15) {
            let t = r.below(n as u64) as usize;
            let prop = match property(kinds[t]) {
                Some("marker-start") => ["marker-start", "marker-end"][r.below(2) as usize],
                Some("fill") => ["fill", "stroke"][r.below(2) as usize],
                _ => "fill",
            };
            let url = format!("url(#{})", name(ids[t]));
            let attr = match r.below(3) {
                0 => format!(r#"{prop}="{url}""#),
                1 => format!(r#"style="{prop}: {url}""#),
                _ => {
                    let c = class();
                    css.push_str(&format!(".c{c}{{{prop}:{url}}}"));
                    format!(r#"class="c{c}""#)
                }
            };
            let around = r.below(3) as usize;
            format!(
                "<g {attr}>{}{el}{}</g>",
                "<g>".repeat(around),
                "</g>".repeat(around)
            )
        } else {
            el
        };
        body.push_str(&el);
    }
    let root = if r.chance(70) {
        0
    } else {
        r.below(n as u64) as usize
    };
    let top = reference(r, root, &mut css);
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><style>{css}</style><defs>{body}</defs>{top}</svg>"#
    )
}

/// A review-style chain: `n` elements of one kind, each `d` deep around a reference to the one
/// before (by attribute, `style`, sheet class or, for `<use>`, href), after empty decoys of the
/// same ids now and then: the documents that test the depth bound near its edge.
fn chain(r: &mut Rng) -> String {
    let kind = ["pattern", "mask", "clipPath", "g", "filter"][r.below(5) as usize];
    let n = 1 + r.below(200) as usize;
    let d = if r.chance(50) {
        r.below(8)
    } else {
        r.below(100)
    } as usize;
    let decoy = r.chance(20);
    let (mut css, mut body) = (String::new(), String::new());
    let open = |i: usize| match kind {
        "pattern" => {
            format!(r#"<pattern id="p{i}" width="4" height="4" patternUnits="userSpaceOnUse">"#)
        }
        "filter" => format!(r#"<g id="p{i}">"#),
        other => format!(r#"<{other} id="p{i}">"#),
    };
    let close = match kind {
        "filter" => "</g>".to_string(),
        other => format!("</{other}>"),
    };
    if decoy {
        for i in 0..n {
            body.push_str(&format!("{}{close}", open(i)));
        }
    }
    let shape = |r: &mut Rng, i: usize, css: &mut String| -> String {
        let (prop, target) = match kind {
            "pattern" => ("fill", format!("p{i}")),
            "mask" => ("mask", format!("p{i}")),
            "clipPath" => ("clip-path", format!("p{i}")),
            "filter" => ("filter", format!("f{i}")),
            _ => return format!(r##"<use href="#p{i}"/>"##),
        };
        match r.below(3) {
            0 => format!(r#"<rect width="2" height="2" {prop}="url(#{target})"/>"#),
            1 => format!(r#"<rect width="2" height="2" style="{prop}:url(#{target})"/>"#),
            _ => {
                css.push_str(&format!(".k{i}{{{prop}:url(#{target})}}"));
                format!(r#"<rect width="2" height="2" class="k{i}"/>"#)
            }
        }
    };
    for i in 0..n {
        let inner = if i == 0 {
            r#"<rect width="1" height="1" fill="white"/>"#.to_string()
        } else {
            shape(r, i - 1, &mut css)
        };
        if kind == "filter" {
            body.push_str(&format!(
                r##"<filter id="f{i}"><feImage href="#p{i}"/></filter>"##
            ));
        }
        body.push_str(&format!(
            "{}{}{inner}{}{close}",
            open(i),
            "<g>".repeat(d),
            "</g>".repeat(d)
        ));
    }
    let top = shape(r, n - 1, &mut css);
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><style>{css}</style><defs>{body}</defs>{top}</svg>"#
    )
}

struct NoFonts;

impl fin_text::FontBytes for NoFonts {
    fn get(&self, _: &str) -> Option<Arc<[u8]>> {
        None
    }
}

/// `f` on a 2 MiB thread, within `limit`.
fn within<T: Send + 'static>(limit: Duration, f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || {
            let _ = tx.send(f());
        })
        .unwrap();
    rx.recv_timeout(limit).ok()
}

#[test]
fn random_reference_graphs_are_refused_or_render_on_a_small_stack() {
    let started = Instant::now();
    let mut rng = Rng(0x5eed_6d14);
    let (mut refused, mut rendered) = (0u64, 0u64);
    let mut reasons = std::collections::BTreeMap::new();
    for case in 0..CASES {
        let text = if rng.chance(40) {
            chain(&mut rng)
        } else {
            document(&mut rng)
        };
        let probe = text.clone();
        let facts = within(Duration::from_secs(10), move || {
            fin_graphics::svg::sanitise(&probe)
        })
        .unwrap_or_else(|| panic!("case {case}: the sanitiser hung:\n{text}"));
        if let Err(e) = facts {
            refused += 1;
            let why = e.details["reason"]
                .as_str()
                .unwrap_or("")
                .split(" (")
                .next()
                .unwrap_or("")
                .to_string();
            *reasons.entry(why).or_insert(0u64) += 1;
            continue;
        }
        let doc = text.clone();
        let out = within(Duration::from_secs(10), move || {
            let tree = fin_graphics::svg::load(doc.as_bytes(), &NoFonts, &[])?;
            fin_graphics::svg::raster(&tree, Size::new(16, 16))
        })
        .unwrap_or_else(|| panic!("case {case}: accepted but did not render in 10 s:\n{text}"));
        out.unwrap_or_else(|e| panic!("case {case}: accepted but {e:?}:\n{text}"));
        rendered += 1;
    }
    println!(
        "{CASES} cases: {refused} refused ({reasons:?}), {rendered} rendered on 2 MiB, in {:?}",
        started.elapsed()
    );
    assert!(
        refused > CASES / 20 && rendered > CASES / 20,
        "{refused} / {rendered}"
    );
}

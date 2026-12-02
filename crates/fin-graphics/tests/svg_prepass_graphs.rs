//! The sanitiser's reference graph (6D Task 14 re-review of 0e7035d5): every input the review
//! made, from its generators (`gen.py`, `gen2.py`), is refused or converts safely. Each runs on
//! a thread with a time limit, so a hang fails the test instead of stalling it (inline on wasm,
//! which has no threads).

#![cfg(feature = "svg")]

#[cfg(not(target_family = "wasm"))]
use std::sync::mpsc;
use std::time::{Duration, Instant};

use fin_graphics::svg::{
    MAX_SELECTOR_COMBINATORS, MAX_TEXT_CHARS, MAX_TEXT_SHAPING, MAX_TREF_SCAN,
    POSITIONED_CHAR_WEIGHT, SvgFacts, TEXT_SPAN_WEIGHT, sanitise,
};

/// [`MAX_TEXT_CHARS`] as a count.
const CAP: usize = MAX_TEXT_CHARS as usize;

const H: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="10" height="10">"#;
const PAT: &str = r#"width="10" height="10" patternUnits="userSpaceOnUse""#;

fn doc(body: &str) -> String {
    format!("{H}{body}</svg>")
}

/// `sanitise` on a 2 MiB thread, within 20 s.
#[cfg(not(target_family = "wasm"))]
fn run(text: String) -> Result<SvgFacts, fin_core::CoreError> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || {
            let _ = tx.send(sanitise(&text));
        })
        .unwrap();
    rx.recv_timeout(Duration::from_secs(20))
        .expect("the sanitiser answers within 20 s")
}

/// wasm32-wasip1 has no threads (#228): inline, on the runtime's stack.
#[cfg(target_family = "wasm")]
fn run(text: String) -> Result<SvgFacts, fin_core::CoreError> {
    sanitise(&text)
}

fn refused(name: &str, text: String) -> String {
    match run(text) {
        Err(e) => {
            assert_eq!(e.code, "SVG_UNSAFE", "{name}: {e:?}");
            e.details["reason"].as_str().unwrap().to_string()
        }
        Ok(f) => panic!("{name}: accepted {f:?}"),
    }
}

fn nest(d: usize, inner: &str) -> String {
    format!("{}{inner}{}", "<g>".repeat(d), "</g>".repeat(d))
}

/// gen.py's `chain`: `n` patterns (or masks) each `d` deep around a reference to the one before,
/// under ids in `idattr`, after empty decoys of each when `decoy`.
fn chain(n: usize, d: usize, idattr: &str, decoy: bool, kind: &str) -> String {
    let pat = if kind == "pattern" { PAT } else { "" };
    let mut s = String::new();
    if decoy {
        for i in 0..n {
            s.push_str(&format!(r#"<{kind} id="p{i}" {pat}/>"#));
        }
    }
    for i in 0..n {
        let r = match (i, kind) {
            (0, _) => String::new(),
            (_, "pattern") => format!(r#"fill="url(#p{})""#, i - 1),
            _ => format!(r#"mask="url(#p{})""#, i - 1),
        };
        let paint = if kind == "pattern" {
            ""
        } else {
            r#"fill="white""#
        };
        let inner = format!(r#"<rect width="5" height="5" {paint} {r}/>"#);
        s.push_str(&format!(
            r#"<{kind} {idattr}="p{i}" {pat}>{}</{kind}>"#,
            nest(d, &inner)
        ));
    }
    let attr = if kind == "pattern" { "fill" } else { "mask" };
    s.push_str(&format!(
        r#"<rect width="10" height="10" {attr}="url(#p{})"/>"#,
        n - 1
    ));
    doc(&s)
}

/// A 3-cycle through `<style>` classes: `prop` on elements of `tag` (with `extra` inside).
fn css_cycle(tag: &str, prop: &str, extra: &str) -> String {
    let id = |i: usize| format!("x{i}");
    let css = format!(
        "<style>.a{{{prop}:url(#{})}} .b{{{prop}:url(#{})}} .c{{{prop}:url(#{})}}</style>",
        id(2),
        id(3),
        id(1)
    );
    let mut s = css;
    for (i, class) in [(1, "a"), (2, "b"), (3, "c")] {
        s.push_str(&format!(
            r#"<{tag} id="{}" {extra}><rect class="{class}" width="5" height="5" fill="white"/></{tag}>"#,
            id(i)
        ));
    }
    s.push_str(&format!(
        r#"<rect width="10" height="10" {prop}="url(#x1)"/>"#
    ));
    doc(&s)
}

#[test]
fn style_sheet_cycles_are_refused() {
    for (name, text) in [
        ("css_pattern_3cycle", css_cycle("pattern", "fill", PAT)),
        ("css_mask_3cycle", css_cycle("mask", "mask", "")),
        ("css_clip_3cycle", css_cycle("clipPath", "clip-path", "")),
        (
            "css_feimage_3cycle",
            doc(concat!(
                "<style>.a{filter:url(#f2)} .b{filter:url(#f3)} .c{filter:url(#f1)}</style>",
                r##"<filter id="f1"><feImage href="#r1"/></filter><filter id="f2"><feImage href="#r2"/></filter><filter id="f3"><feImage href="#r3"/></filter>"##,
                r#"<rect id="r1" class="a" width="5" height="5"/><rect id="r2" class="b" width="5" height="5"/><rect id="r3" class="c" width="5" height="5"/>"#,
                r#"<rect width="10" height="10" filter="url(#f1)"/>"#
            )),
        ),
        (
            "css_marker_3cycle",
            doc(concat!(
                "<style>.a{marker-start:url(#k2)} .b{marker-start:url(#k3)} .c{marker-start:url(#k1)}</style>",
                r#"<marker id="k1"><path class="a" d="M0 0L5 5"/></marker><marker id="k2"><path class="b" d="M0 0L5 5"/></marker><marker id="k3"><path class="c" d="M0 0L5 5"/></marker>"#,
                r#"<path d="M0 0L10 10" class="a"/>"#
            )),
        ),
    ] {
        let r = refused(name, text);
        assert!(r.contains("cycle"), "{name}: {r}");
    }
    // A sheet whose `type` is not CSS is not applied (by usvg either): its rules make no edges.
    let ignored =
        css_cycle("pattern", "fill", PAT).replace("<style>", r#"<style type="text/x-other">"#);
    run(ignored).unwrap();
}

#[test]
fn duplicate_ids_reach_every_definition() {
    for (name, text) in [
        (
            "dupid_pattern_400x100",
            chain(400, 100, "id", true, "pattern"),
        ),
        ("dupid_mask_400x100", chain(400, 100, "id", true, "mask")),
        (
            "xmlid_pattern_400x100",
            chain(400, 100, "xml:id", false, "pattern"),
        ),
        (
            "xmlid_mask_400x100",
            chain(400, 100, "xml:id", false, "mask"),
        ),
        (
            "dupid_pattern_130x60",
            chain(130, 60, "id", true, "pattern"),
        ),
    ] {
        let r = refused(name, text);
        assert!(r.contains("nest deeper"), "{name}: {r}");
    }
    let mut s =
        format!(r#"<pattern id="p1" {PAT}/><pattern id="p2" {PAT}/><pattern id="p3" {PAT}/>"#);
    for (i, next) in [(1, 2), (2, 3), (3, 1)] {
        s.push_str(&format!(
            r#"<pattern id="p{i}" {PAT}><rect width="5" height="5" fill="url(#p{next})"/></pattern>"#
        ));
    }
    s.push_str(r#"<rect width="10" height="10" fill="url(#p1)"/>"#);
    assert!(refused("dupid_pattern_3cycle", doc(&s)).contains("cycle"));
    let mut s = String::new();
    for i in 0..300 {
        s.push_str(&format!(r#"<g id="r{i}"/>"#));
    }
    for i in 0..300 {
        let f = if i > 0 {
            format!(r#" filter="url(#f{})""#, i - 1)
        } else {
            String::new()
        };
        s.push_str(&format!(
            r##"<filter id="f{i}"><feImage href="#r{i}"/></filter>"##
        ));
        s.push_str(&format!(
            r#"<g id="r{i}">{}</g>"#,
            nest(60, &format!(r#"<rect width="5" height="5"{f}/>"#))
        ));
    }
    s.push_str(r#"<rect width="10" height="10" filter="url(#f299)"/>"#);
    assert!(refused("dupid_feimage_300x60", doc(&s)).contains("nest deeper"));
}

#[test]
fn href_template_cycles_are_refused() {
    let dup = doc(concat!(
        r##"<linearGradient id="b"/><linearGradient id="a" href="#b"/>"##,
        r##"<linearGradient id="c" href="#b"/><linearGradient id="b" href="#c"/>"##,
        r#"<rect width="10" height="10" fill="url(#a)"/>"#
    ));
    assert!(refused("dupid_grad_cycle", dup).contains("cycle"));
    let xml = doc(concat!(
        r##"<linearGradient id="a" href="#b"/><linearGradient xml:id="b" href="#c"/>"##,
        r##"<linearGradient xml:id="c" href="#b"/><rect width="10" height="10" fill="url(#a)"/>"##
    ));
    assert!(refused("xmlid_grad_cycle", xml).contains("cycle"));
    let mut s = String::new();
    for (i, next) in [(1, 2), (2, 3), (3, 1)] {
        let id = if i == 1 { "id" } else { "xml:id" };
        s.push_str(&format!(
            r#"<pattern {id}="p{i}" {PAT}><rect width="5" height="5" fill="url(#p{next})"/></pattern>"#
        ));
    }
    s.push_str(r#"<rect width="10" height="10" fill="url(#p1)"/>"#);
    assert!(refused("xmlid_pattern_3cycle", doc(&s)).contains("cycle"));
}

#[test]
fn style_attribute_cycles_are_refused() {
    let cycle = |fill: &str| {
        let mut s = String::new();
        for (i, next) in [(1, 2), (2, 3), (3, 1)] {
            s.push_str(&format!(
                r#"<pattern id="p{i}" {PAT}><rect width="5" height="5" style="fill:{fill}(#p{next})"/></pattern>"#
            ));
        }
        s.push_str(r#"<rect width="10" height="10" fill="url(#p1)"/>"#);
        doc(&s)
    };
    assert!(refused("style_attr_3cycle", cycle("url")).contains("cycle"));
    // A CSS escape (`\75` is `u`) is not a reference to usvg, which draws it as no paint.
    run(cycle("\\75rl")).unwrap();
}

/// Illustrator writes one class per gradient: each rule names its target, which only the elements
/// of that class reach, so the path stays two hops deep.
fn illustrator(n: usize) -> String {
    let mut s = String::from(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10" width="100" height="100"><defs><style>"#,
    );
    for i in 0..n {
        s.push_str(&format!(".cls-{i}{{fill:url(#linear-gradient-{i});}}"));
    }
    s.push_str("</style>");
    for i in 0..n {
        s.push_str(&format!(r##"<linearGradient id="linear-gradient-{i}" x1="0" y1="0" x2="10" y2="10" gradientUnits="userSpaceOnUse"><stop offset="0" stop-color="#fff"/><stop offset="1" stop-color="#000"/></linearGradient>"##));
    }
    s.push_str("</defs>");
    for i in 0..n {
        s.push_str(&format!(
            r#"<rect class="cls-{i}" x="{}" y="{}" width="1" height="1"/>"#,
            i % 10,
            i / 10
        ));
    }
    s.push_str("</svg>");
    s
}

#[test]
fn illustrator_class_gradients_are_accepted() {
    for n in [40, 53, 60, 500] {
        run(illustrator(n)).unwrap_or_else(|e| panic!("{n} gradients: {e:?}"));
    }
}

#[test]
fn text_characters_are_bounded() {
    let text = |n: usize| {
        doc(&format!(
            r#"<text font-family="X">{}</text>"#,
            "a".repeat(n)
        ))
    };
    assert!(refused("text_1.1m", text(1_100_000)).contains("characters of text"));
    assert!(refused("text_cap", text(CAP + 1)).contains("characters of text"));
    // Under the cap in short texts (one long chunk is the shaping bound's: chars²/256).
    run(doc(&format!(
        r#"<text font-family="X">{}</text>"#,
        "a".repeat(100)
    )
    .repeat(CAP * 3 / 4 / 101)))
    .unwrap();
    // A `<use>` of a text counts it again.
    let used = doc(&format!(
        r##"<defs><text id="t" font-family="X">{}</text></defs>{}"##,
        "a".repeat(CAP / 4),
        r##"<use href="#t"/>"##.repeat(4)
    ));
    assert!(refused("text_used_4x", used).contains("characters of text"));
    // Text outside `<text>` (a `<desc>`) is not laid out, so not counted.
    run(doc(&format!("<desc>{}</desc>", "a".repeat(2_000_000)))).unwrap();
}

/// gen.py's patterns: `<pattern id>` around an unpainted `<rect>`.
fn pat(id: &str) -> String {
    format!(r#"<pattern id="{id}" {PAT}><rect width="5" height="5"/></pattern>"#)
}

/// Re-review N1: usvg takes an unpainted shape's paint from its nearest ancestor that sets one,
/// which for a pattern's (mask's, marker's, `feImage` target's) content can be outside it.
#[test]
fn inherited_paint_is_a_reference() {
    let rect = r#"<rect width="10" height="10" fill="url(#p0)"/>"#;
    let ring = |attr: &dyn Fn(usize) -> String| {
        let mut s = String::new();
        for i in 0..3 {
            s.push_str(&format!(
                "<g {}>{}</g>",
                attr((i + 1) % 3),
                pat(&format!("p{i}"))
            ));
        }
        doc(&format!("{s}{rect}"))
    };
    let cycles = [
        // The review's 286-byte abort.
        (
            "inh_pattern_1cycle",
            doc(&format!(r#"<g fill="url(#p0)">{}</g>{rect}"#, pat("p0"))),
        ),
        (
            "inh_pattern_3cycle",
            ring(&|n| format!(r#"fill="url(#p{n})""#)),
        ),
        (
            "inh_style_3cycle",
            ring(&|n| format!(r#"style="fill: url(#p{n})""#)),
        ),
        (
            "inh_css_pattern_3cycle",
            ring(&|n| format!(r#"class="{}""#, ["c", "a", "b"][n])).replace(
                H,
                &format!(
                    "{H}<style>.a{{fill:url(#p1)}} .b{{fill:url(#p2)}} .c{{fill:url(#p0)}}</style>"
                ),
            ),
        ),
        (
            "inh_stroke_cycle",
            doc(&format!(
                r#"<g stroke="url(#p)"><pattern id="p" {PAT}><rect width="5" height="5" fill="red"/></pattern></g><rect width="10" height="10" fill="url(#p)"/>"#
            )),
        ),
        (
            "inh_mask_cycle",
            doc(&format!(
                r#"<g fill="url(#p)"><mask id="m"><rect width="5" height="5"/></mask></g><pattern id="p" {PAT}><rect width="5" height="5" mask="url(#m)"/></pattern><rect width="10" height="10" fill="url(#p)"/>"#
            )),
        ),
        (
            "inh_feimage_cycle",
            doc(&format!(
                r##"<filter id="f"><feImage href="#r"/></filter><g fill="url(#p)"><rect id="r" width="5" height="5"/></g><pattern id="p" {PAT}><rect width="5" height="5" filter="url(#f)" fill="red"/></pattern><rect width="10" height="10" fill="url(#p)"/>"##
            )),
        ),
        (
            "inh_marker_cycle",
            doc(
                r#"<g style="marker: url(#k)"><marker id="k"><path d="M0 0L5 5"/></marker></g><path d="M0 0L10 10" marker-end="url(#k)"/>"#,
            ),
        ),
        // Three groups up, and through an `inherit` that defers to the outer group.
        (
            "inh_far_cycle",
            doc(&format!(
                r#"<g fill="url(#p0)"><g fill="inherit"><g>{}</g></g></g>{rect}"#,
                pat("p0")
            )),
        ),
    ];
    for (name, text) in cycles {
        let r = refused(name, text);
        assert!(r.contains("cycle"), "{name}: {r}");
    }
    // gen.py's `inh_chain`: patterns each inheriting the next one's paint, no cycle.
    let mut s = String::new();
    for i in 0..400 {
        s.push_str(&format!(
            r#"<g fill="url(#p{})">{}</g>"#,
            i + 1,
            pat(&format!("p{i}"))
        ));
    }
    s.push_str(&pat("p400"));
    assert!(refused("inh_chain_400", doc(&format!("{s}{rect}"))).contains("nest deeper"));
    // The paint applies where it is used: deep inside a `<use>` of a 200-deep group, ten times.
    let mut s = format!(
        r#"<defs><g id="deep">{}</g></defs>"#,
        nest(200, r#"<rect width="1" height="1"/>"#)
    );
    for i in 0..10 {
        let paint = if i == 0 {
            "red".to_string()
        } else {
            format!("url(#p{})", i - 1)
        };
        s.push_str(&format!(
            r##"<pattern id="p{i}" {PAT}><g fill="{paint}"><use href="#deep"/></g></pattern>"##
        ));
    }
    s.push_str(r#"<rect width="10" height="10" fill="url(#p9)"/>"#);
    assert!(refused("inh_deep_use_10", doc(&s)).contains("nest deeper"));
    // Not cycles: a gradient inside the group it fills (its stops paint nothing), and a nearer
    // `fill="red"` that the pattern's content takes instead.
    run(doc(r##"<g fill="url(#g)"><linearGradient id="g"><stop offset="0" stop-color="#f00"/></linearGradient><rect width="10" height="10"/></g>"##)).unwrap();
    run(doc(&format!(
        r#"<g fill="url(#p0)"><g fill="red">{}</g></g>{rect}"#,
        pat("p0")
    )))
    .unwrap();
}

/// Re-review N2: svgtypes ends an IRI at a space only, so `#p&#9;` names the id `"p\t"`.
#[test]
fn ids_with_white_space_are_references() {
    for (ws, label) in [
        ("&#9;", "tab"),
        ("&#10;", "nl"),
        ("&#13;", "cr"),
        ("&#160;", "nbsp"),
    ] {
        let grad = doc(&format!(
            r##"<linearGradient id="a" href="#b{ws}"/><linearGradient id="b{ws}" href="#c{ws}"/><linearGradient id="c{ws}" href="#b{ws}"/><rect width="10" height="10" fill="url(#a)"/>"##
        ));
        assert!(refused(&format!("ws_id_grad_cycle_{label}"), grad).contains("cycle"));
        let mut s = String::new();
        for i in 0..3 {
            s.push_str(&format!(
                r#"<pattern id="p{i}{ws}" {PAT}><rect width="5" height="5" fill="url(#p{}{ws})"/></pattern>"#,
                (i + 1) % 3
            ));
        }
        s.push_str(&format!(
            r#"<rect width="10" height="10" fill="url(#p0{ws})"/>"#
        ));
        assert!(refused(&format!("ws_id_pattern_3cycle_{label}"), doc(&s)).contains("cycle"));
        // Leading white space, on the id and in a quoted `url()`.
        let lead = doc(&format!(
            r##"<pattern id="{ws}p" {PAT}><rect width="5" height="5" fill="url('#{ws}p')"/></pattern><rect width="10" height="10" fill="url(#{ws}p)"/>"##
        ));
        assert!(refused(&format!("ws_id_lead_{label}"), lead).contains("cycle"));
    }
}

/// gen2.py: a rule of `k` descendant `g`s after an `x` that never matches, on 200 nested `<g>`s.
fn backtrack(k: usize, decl: &str) -> String {
    let sel = format!("x{}", " g".repeat(k));
    doc(&format!(
        r#"<style>{sel}{{{decl}}}</style><linearGradient id="a"/>{}"#,
        nest(200, r#"<rect width="1" height="1"/>"#)
    ))
}

/// Re-review N3: simplecss backtracks over every ancestor at each descendant combinator, so a
/// selector's cost is bounded before anything matches it.
#[test]
fn selector_matching_cost_is_bounded() {
    for k in [3, 4, 8] {
        for decl in ["fill:red", "fill:url(#a)"] {
            let started = Instant::now();
            let r = refused(&format!("css_backtrack_k{k} {decl}"), backtrack(k, decl));
            assert!(r.contains("style sheets"), "k{k}: {r}");
            assert!(
                started.elapsed() < Duration::from_secs(2),
                "k{k}: {:?}",
                started.elapsed()
            );
        }
    }
    let combinators = doc(&format!(
        "<style>{}{{fill:red}}</style>",
        vec!["g"; MAX_SELECTOR_COMBINATORS as usize + 2].join(" > ")
    ));
    assert!(refused("cap + 1 combinators", combinators).contains("combinators"));
    // Real sheets pass: descendant rules on a document 100 deep, a long child chain, and a
    // backtracking rule on a shallow document.
    let mut ok = String::from(
        r##"<style>svg g path{fill:url(#a)} .a .b > rect{stroke:red} g:first-child [id] {fill:blue}</style><linearGradient id="a"/>"##,
    );
    ok.push_str(&nest(100, &r#"<path d="M0 0L1 1"/>"#.repeat(50)));
    ok.push_str(&format!(
        "<style>svg{} > rect{{fill:red}}</style>{}",
        " > g".repeat(15),
        nest(15, r#"<rect width="1" height="1"/>"#)
    ));
    run(doc(&ok)).unwrap();
    run(doc(&format!(
        "<style>{}{{fill:red}}</style>{}",
        ["g"; 9].join(" "),
        nest(12, r#"<rect width="1" height="1"/>"#)
    )))
    .unwrap();
}

/// Re-review N4 and S1: a `tref` lays out all the text of the element it names, and each one is
/// a scan of the document.
#[test]
fn tref_text_and_lookups_are_bounded() {
    let big = "A".repeat(CAP / 2 + 10_000);
    for (name, target) in [
        ("tref_g", format!(r#"<g id="d"><title>{big}</title></g>"#)),
        ("tref_desc", format!(r#"<desc id="d">{big}</desc>"#)),
    ] {
        let text = doc(&format!(
            r##"{target}<text y="5">{}</text>"##,
            r##"<tref href="#d"/>"##.repeat(2)
        ));
        assert!(refused(name, text).contains("characters of text"), "{name}");
    }
    // usvg reads `xlink:href` before `href`: each is counted.
    let both = doc(&format!(
        r##"<desc id="d">{big}</desc><desc id="e">x</desc><text y="5">{}</text>"##,
        r##"<tref href="#e" xlink:href="#d"/>"##.repeat(2)
    ));
    assert!(refused("tref_xlink", both).contains("characters of text"));
    // gen.py's `tref_quad`: many `tref`s, the target last (each its own chunk, so the shaping
    // bound is not what refuses it).
    let quad = |n: usize| {
        doc(&format!(
            r##"<text y="5">{}</text>{}<desc id="z">x</desc>"##,
            r##"<tref href="#z" x="1"/>"##.repeat(n),
            "<g/>".repeat(n)
        ))
    };
    // `n` trefs over about 4n nodes: 4n² visits, past the scan bound at n = √MAX_TREF_SCAN.
    let n = MAX_TREF_SCAN.isqrt() as usize;
    assert!(refused("tref_quad_cap", quad(n)).contains("tref"));
    run(quad(100)).unwrap();
}

/// Re-review S2: an `x` list starts a chunk per character, and a `tspan` per character costs
/// about as much; both are weighted. One-chunk text is quadratic to shape.
#[test]
fn positioned_text_is_weighted() {
    let xs = |n: usize| {
        (0..n)
            .map(|i| (i % 100).to_string())
            .collect::<Vec<_>>()
            .join(" ")
    };
    let x = |n: usize| {
        doc(&format!(
            r#"<text font-family="X" x="{}">{}</text>"#,
            xs(n),
            "a".repeat(n)
        ))
    };
    // A positioned character weighs 1 + POSITIONED_CHAR_WEIGHT.
    let per = 1 + POSITIONED_CHAR_WEIGHT as usize;
    assert!(refused("text_x_cap", x(CAP / per + 1_000)).contains("characters of text"));
    run(x(CAP * 3 / 4 / per)).unwrap();
    let tspans = |n: usize| {
        doc(&format!(
            r#"<text font-family="X">{}</text>"#,
            "<tspan>a</tspan>".repeat(n)
        ))
    };
    // A one-character `tspan` weighs 1 + TEXT_SPAN_WEIGHT.
    let per = 1 + TEXT_SPAN_WEIGHT as usize;
    assert!(refused("text_tspans_cap", tspans(CAP / per + 1_000)).contains("characters of text"));
    // `n` one-character `tspan`s in one chunk shape in about n² steps: few characters, but
    // past MAX_TEXT_SHAPING at 4/3 of its square root.
    let n = MAX_TEXT_SHAPING.isqrt() as usize * 4 / 3;
    assert!(n * per < CAP);
    assert!(refused("text_tspans_shaping", tspans(n)).contains("shap"));
    // Illustrator's kerning: a `tspan` with its own `x` for every few characters.
    let kerned: String = (0..5_000)
        .map(|i| format!(r#"<tspan x="{}" y="10">ab</tspan>"#, i % 100))
        .collect();
    run(doc(&format!(r#"<text font-family="X">{kerned}</text>"#))).unwrap();
}

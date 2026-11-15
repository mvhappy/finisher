//! The sanitiser's reference graph (6D Task 14 re-review of 0e7035d5): every input the review
//! made, from its generators (`gen.py`, `gen2.py`), is refused or converts safely. Each runs on
//! a thread with a time limit, so a hang fails the test instead of stalling it.

use std::sync::mpsc;
use std::time::Duration;

use fin_probe::svg::{SvgFacts, sanitise};

const H: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="10" height="10">"#;
const PAT: &str = r#"width="10" height="10" patternUnits="userSpaceOnUse""#;

fn doc(body: &str) -> String {
    format!("{H}{body}</svg>")
}

/// `sanitise` on a 2 MiB thread, within 20 s.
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
    run(text(100_000)).unwrap();
    // A `<use>` of a text counts it again.
    let used = doc(&format!(
        r##"<defs><text id="t" font-family="X">{}</text></defs>{}"##,
        "a".repeat(300_000),
        r##"<use href="#t"/>"##.repeat(4)
    ));
    assert!(refused("text_used_4x", used).contains("characters of text"));
    // Text outside `<text>` (a `<desc>`) is not laid out, so not counted.
    run(doc(&format!("<desc>{}</desc>", "a".repeat(2_000_000)))).unwrap();
}

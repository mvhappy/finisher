//! The SVG sanitiser (6D Decision 13): one function, `fin_probe::svg::sanitise`, used at add and
//! again by the worker. What it refuses is `SVG_UNSAFE {reason}`; what does not parse is
//! `SVG_INVALID {reason}`.

use fin_core::CoreError;
use fin_probe::fixtures::write_png;
use fin_probe::probe;
use fin_probe::svg::{SvgFacts, sanitise};

const NS: &str = r#"xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink""#;

fn svg(body: &str) -> String {
    format!(r#"<svg {NS} width="64" height="32" viewBox="0 0 64 32">{body}</svg>"#)
}

fn refused(text: &str) -> CoreError {
    let e = sanitise(text).expect_err("refused");
    assert!(e.code == "SVG_UNSAFE" || e.code == "SVG_INVALID", "{e:?}");
    assert!(e.details["reason"].is_string(), "{e:?}");
    e
}

fn unsafe_reason(text: &str) -> String {
    let e = refused(text);
    assert_eq!(e.code, "SVG_UNSAFE", "{e:?}");
    e.details["reason"].as_str().unwrap().to_string()
}

fn base64(bytes: &[u8]) -> String {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= c.len() {
                out.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn png_bytes(w: u32, h: u32) -> Vec<u8> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.png");
    write_png(&path, w, h);
    std::fs::read(&path).unwrap()
}

#[test]
fn plain_svg_is_sanitised_with_its_size() {
    let facts: SvgFacts =
        sanitise(&svg(r##"<rect width="10" height="10" fill="#f00"/>"##)).unwrap();
    assert_eq!((facts.size.width, facts.size.height), (64, 32));
    assert!(facts.fonts.is_empty());
}

#[test]
fn script_refused() {
    assert!(unsafe_reason(&svg("<script>alert(1)</script>")).contains("script"));
    // Any namespace, any case.
    assert!(unsafe_reason(&svg(r#"<x:SCRIPT xmlns:x="urn:x"/>"#)).contains("script"));
    // SVG Tiny's `handler` runs script too.
    assert!(unsafe_reason(&svg("<handler/>")).contains("handler"));
}

#[test]
fn foreign_object_refused() {
    let r = unsafe_reason(&svg(
        r#"<foreignObject width="10" height="10"><div xmlns="http://www.w3.org/1999/xhtml">x</div></foreignObject>"#,
    ));
    assert!(r.contains("foreignObject"), "{r}");
}

#[test]
fn event_attribute_refused() {
    for attr in ["onload", "onclick", "ONMOUSEOVER", "onbegin"] {
        let r = unsafe_reason(&svg(&format!(
            r#"<rect width="1" height="1" {attr}="x()"/>"#
        )));
        assert!(r.contains(attr), "{r}");
    }
    // Attribute names that are not ASCII are read, not sliced (a fuzz find).
    sanitise(&svg(
        "<rect width=\"1\" height=\"1\" f\u{e9}ll=\"x\" o\u{e9}=\"y\"/>",
    ))
    .unwrap();
    // On the root too.
    let root = format!(r#"<svg {NS} width="1" height="1" onload="x()"/>"#);
    assert!(unsafe_reason(&root).contains("onload"));
}

#[test]
fn external_href_refused() {
    for body in [
        r#"<image href="https://example.com/a.png" width="1" height="1"/>"#,
        r#"<image xlink:href="file:///etc/passwd" width="1" height="1"/>"#,
        r#"<image href="a.png" width="1" height="1"/>"#,
        r#"<use href="other.svg#x"/>"#,
        r#"<a href="javascript:alert(1)"><rect width="1" height="1"/></a>"#,
        r#"<filter id="f"><feImage href="https://example.com/a.png"/></filter>"#,
        r#"<rect width="1" height="1" fill="url(https://example.com/p.svg#g)"/>"#,
        r#"<rect width="1" height="1" style="fill: url('other.svg#g')"/>"#,
    ] {
        let r = unsafe_reason(&svg(body));
        assert!(r.contains("external"), "{body}: {r}");
    }
    // Local references are fine.
    sanitise(&svg(
        r##"<defs><linearGradient id="g"><stop offset="0" stop-color="#000"/></linearGradient><rect id="r" width="2" height="2"/></defs>
            <use href="#r"/><use xlink:href="#r" x="4"/><rect width="1" height="1" fill="url(#g)"/>"##,
    ))
    .unwrap();
}

#[test]
fn external_css_refused() {
    let r = unsafe_reason(&svg(
        r#"<style>@import url("https://example.com/a.css");</style>"#,
    ));
    assert!(r.contains("external CSS"), "{r}");
    let r = unsafe_reason(&svg(
        r#"<style>rect { fill: url(https://example.com/x.svg#p) }</style>"#,
    ));
    assert!(r.contains("external"), "{r}");
    let pi = format!(
        "<?xml-stylesheet href=\"https://example.com/a.css\"?>{}",
        svg("<rect width=\"1\" height=\"1\"/>")
    );
    assert!(unsafe_reason(&pi).contains("external CSS"));
    // A local style sheet is fine.
    sanitise(&svg(
        "<style>rect { fill: red }</style><rect width=\"1\" height=\"1\"/>",
    ))
    .unwrap();
}

#[test]
fn data_png_allowed() {
    let png = base64(&png_bytes(4, 2));
    for mime in ["image/png", "IMAGE/PNG"] {
        let body = format!(r#"<image width="4" height="2" href="data:{mime};base64,{png}"/>"#);
        sanitise(&svg(&body)).unwrap();
    }
    // Other types are not.
    for (mime, data) in [
        ("image/svg+xml", base64(svg("").as_bytes())),
        ("image/gif", base64(b"GIF89a\x01\x00\x01\x00\x00\x00\x00;")),
        ("text/html", base64(b"<b>x</b>")),
    ] {
        let body = format!(r#"<image width="4" height="2" href="data:{mime};base64,{data}"/>"#);
        let r = unsafe_reason(&svg(&body));
        assert!(r.contains("PNG, JPEG or WebP"), "{mime}: {r}");
    }
    // A PNG type over bytes that are not a PNG.
    let body = format!(
        r#"<image width="4" height="2" href="data:image/png;base64,{}"/>"#,
        base64(b"not a png at all")
    );
    assert!(unsafe_reason(&svg(&body)).contains("PNG, JPEG or WebP"));
    // Over 16 MiB of image data.
    let big = "A".repeat(23 * 1024 * 1024);
    let body = format!(r#"<image width="4" height="2" href="data:image/png;base64,{big}"/>"#);
    assert!(unsafe_reason(&svg(&body)).contains("16 MiB"));
}

#[test]
fn entity_refused() {
    let one = format!("<!DOCTYPE svg [<!ENTITY w \"8\">]><svg {NS} width=\"&w;\" height=\"8\"/>");
    assert!(unsafe_reason(&one).contains("entities"));
}

#[test]
fn node_and_depth_limits() {
    // Deeper than 256 elements.
    let deep = format!("{}{}", "<g>".repeat(300), "</g>".repeat(300));
    assert!(unsafe_reason(&svg(&deep)).contains("deeper than 256"));
    // 256 is fine.
    let ok = format!("{}{}", "<g>".repeat(250), "</g>".repeat(250));
    sanitise(&svg(&ok)).unwrap();
    // More than 1,000,000 nodes.
    let many = "<g/>".repeat(1_000_001);
    assert!(unsafe_reason(&svg(&many)).contains("1000000 nodes"));
    // `<use>` fan-out that would expand past the node limit (a billion laughs without
    // entities): ten uses of ten uses of ... six levels deep.
    let mut body = String::from(r#"<defs><rect id="l0" width="1" height="1"/>"#);
    for i in 1..=7 {
        body.push_str(&format!("<g id=\"l{i}\">"));
        for _ in 0..10 {
            body.push_str(&format!("<use href=\"#l{}\"/>", i - 1));
        }
        body.push_str("</g>");
    }
    body.push_str("</defs><use href=\"#l7\"/>");
    assert!(unsafe_reason(&svg(&body)).contains("expands"));
    // A `<use>` cycle.
    let cycle = r##"<g id="a"><use href="#b"/></g><g id="b"><use href="#a"/></g>"##;
    assert!(unsafe_reason(&svg(cycle)).contains("cycle"));
}

#[test]
fn malformed_invalid() {
    for text in [
        "<svg xmlns=\"http://www.w3.org/2000/svg\"><g></svg>",
        "<html/>",
        "not xml",
        &format!(r#"<svg {NS} width="10cm" height="5cm"/>"#),
    ] {
        let e = refused(text);
        assert_eq!(e.code, "SVG_INVALID", "{text}: {e:?}");
    }
}

#[test]
fn probe_reports_fonts() {
    let text = svg(r#"<style>.t { font-family: 'Styled Face', serif }</style>
           <text font-family="Inter, sans-serif">a</text>
           <g style="font-family: &quot;Roboto Mono&quot;"><text><tspan>b</tspan></text></g>
           <text font-family="monospace">c</text>
           <text>d</text>
           <text class="t" style="font: italic 12px 'Short Hand'">e</text>"#);
    let facts = sanitise(&text).unwrap();
    // Named families as usvg resolves them; a list with no named family reports its generic
    // one, and text with none at all usvg's default, `serif`. The sheet's `.t` family loses to
    // the inline `font` shorthand, so it is not used.
    assert_eq!(
        facts.fonts,
        ["Inter", "Roboto Mono", "Short Hand", "monospace", "serif"]
    );
    // A text with no family, and no sheet naming one, has usvg's default: `serif`, which
    // nothing pins.
    let bare = sanitise(&svg("<text>d</text>")).unwrap();
    assert_eq!(bare.fonts, ["serif"]);
    // No text: no fonts, even with a font-family on a shape.
    let none = sanitise(&svg(r#"<rect font-family="Inter" width="1" height="1"/>"#)).unwrap();
    assert!(none.fonts.is_empty());
    // `asset.probe` answers them as `svgFonts`.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.svg");
    std::fs::write(&path, &text).unwrap();
    let p = probe(&path).unwrap();
    assert_eq!(p.svg_fonts, facts.fonts);
    let v = serde_json::to_value(&p).unwrap();
    assert_eq!(v["svgFonts"][0], "Inter");
    // Absent when there is no text.
    let path = dir.path().join("r.svg");
    std::fs::write(&path, svg("<rect width=\"1\" height=\"1\"/>")).unwrap();
    let v = serde_json::to_value(probe(&path).unwrap()).unwrap();
    assert!(v.get("svgFonts").is_none());
}

#[test]
fn probe_refuses_what_the_sanitiser_refuses() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s.svg");
    std::fs::write(&path, svg("<script>x</script>")).unwrap();
    let e = probe(&path).unwrap_err();
    assert_eq!(e.code, "SVG_UNSAFE");
    assert!(e.details["reason"].as_str().unwrap().contains("script"));
    assert!(e.details["path"].is_string());
    assert!(e.fix.is_some());
}

/// `n` paint servers or masks, each holding `d` nested `<g>` around a reference to the one
/// before (6D Task 14 review B1): small files whose conversion recursed past the stack.
fn chain(kind: &str, n: usize, d: usize) -> String {
    let (open, close) = ("<g>".repeat(d), "</g>".repeat(d));
    let mut s = String::from("<defs>");
    for i in 0..=n {
        let inner = if i == 0 {
            r#"<rect width="1" height="1" fill="white"/>"#.to_string()
        } else {
            match kind {
                "pattern" => format!(r#"<rect width="2" height="2" fill="url(#p{})"/>"#, i - 1),
                "mask" => format!(
                    r#"<rect width="2" height="2" fill="white" mask="url(#p{})"/>"#,
                    i - 1
                ),
                _ => format!(r##"<use href="#p{}"/>"##, i - 1),
            }
        };
        let el = match kind {
            "pattern" => {
                format!(r#"<pattern id="p{i}" width="2" height="2">{open}{inner}{close}</pattern>"#)
            }
            "mask" => format!(r#"<mask id="p{i}">{open}{inner}{close}</mask>"#),
            _ => format!(r#"<g id="p{i}">{open}{inner}{close}</g>"#),
        };
        s.push_str(&el);
    }
    s.push_str("</defs>");
    s.push_str(&match kind {
        "pattern" => format!(r#"<rect width="64" height="32" fill="url(#p{n})"/>"#),
        "mask" => format!(r#"<rect width="64" height="32" mask="url(#p{n})"/>"#),
        _ => format!(r##"<use href="#p{n}"/>"##),
    });
    svg(&s)
}

#[test]
fn reference_nesting_is_bounded() {
    // Each of these overflowed a 2 MiB (and the reviewer's 8 MiB) stack in usvg before the
    // bound; on this test's 2 MiB thread they are refused, not converted.
    for (kind, n, d) in [
        ("pattern", 130, 60),
        ("pattern", 100, 100),
        ("pattern", 700, 0),
        ("mask", 130, 60),
        ("mask", 700, 0),
        ("use", 700, 0),
        ("use", 60, 200),
    ] {
        let r = unsafe_reason(&chain(kind, n, d));
        assert!(r.contains("nest deeper than 320"), "{kind} {n}×{d}: {r}");
    }
    // Modest chains pass: 20 patterns 5 deep, 50 masks, a 250-deep group.
    sanitise(&chain("pattern", 20, 5)).unwrap();
    sanitise(&chain("mask", 50, 0)).unwrap();
    sanitise(&chain("use", 10, 20)).unwrap();
    // Style-sheet references count too: each distinct target lengthens the path.
    let mut css = String::from("<style>");
    let mut defs = String::from("<defs>");
    for i in 0..=120 {
        css.push_str(&format!(".c{i} {{ fill: url(#p{i}) }}"));
        let inner = if i == 0 {
            String::new()
        } else {
            format!(r#"<rect class="c{}" width="2" height="2"/>"#, i - 1)
        };
        defs.push_str(&format!(
            r#"<pattern id="p{i}" width="2" height="2">{inner}</pattern>"#
        ));
    }
    let text = svg(&format!(
        "{css}</style>{defs}</defs><rect class=\"c120\" width=\"64\" height=\"32\"/>"
    ));
    assert!(unsafe_reason(&text).contains("nest deeper"));
}

#[test]
fn url_references_match_in_any_case() {
    // An upper-case `URL(` cycle is a cycle.
    let r = unsafe_reason(&svg(
        r##"<defs><pattern id="a" width="2" height="2"><rect width="1" height="1" fill="URL(#b)"/></pattern><pattern id="b" width="2" height="2"><rect width="1" height="1" fill="Url(#a)"/></pattern></defs><rect width="4" height="4" fill="url(#a)"/>"##,
    ));
    assert!(r.contains("cycle"), "{r}");
}

/// The families are the ones usvg asks for (6D Task 14 review S2): after `<use>`, inheritance,
/// style sheets and `inherit`.
#[test]
fn fonts_are_what_usvg_resolves() {
    let fonts = |body: &str| sanitise(&svg(body)).unwrap().fonts;
    // A `<use>` clone inherits the family where it is used.
    assert_eq!(
        fonts(
            r##"<defs><text id="t">hi</text></defs><g font-family="Evil Font"><use href="#t"/></g>"##
        ),
        ["Evil Font"]
    );
    // A sheet naming a family for shapes does not hide default-family text.
    assert_eq!(
        fonts(
            r#"<style>rect { font-family: Pinned }</style><rect width="1" height="1"/><text>hi</text>"#
        ),
        ["serif"]
    );
    // A sheet rule that does apply to the text is its family.
    assert_eq!(
        fonts(r#"<style>.t { font-family: 'Sheet Face', serif }</style><text class="t">hi</text>"#),
        ["Sheet Face"]
    );
    // `inherit` takes the parent's family.
    assert_eq!(
        fonts(r#"<g font-family="Parent"><text font-family="inherit">hi</text></g>"#),
        ["Parent"]
    );
    // Text in `<defs>` that nothing uses is not drawn, so names nothing.
    assert!(fonts(r#"<defs><text id="t" font-family="Unused">hi</text></defs>"#).is_empty());
}

//! The SVG sanitiser's pre-pass (6D Decision 13): one function, `fin_graphics::svg::sanitise`, run
//! only in workers (`media.svgCheck`, then the look); fin-node parses no SVG. What it refuses is `SVG_UNSAFE {reason}`; what does not parse
//! is `SVG_INVALID {reason}`. It never converts: the conversion's own refusals (an embedded
//! image's bytes) and the font families are `fin-graphics`' (`tests/svg_convert.rs`), run only in
//! `media.svgCheck`'s worker.

#![cfg(feature = "svg")]

use fin_core::CoreError;
use fin_graphics::image::testing::{Meta, png};
use fin_graphics::svg::{SvgFacts, sanitise};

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
    png(w, h, &vec![255; (w * h * 4) as usize], &Meta::default())
}

#[test]
fn plain_svg_is_sanitised_with_its_size() {
    let facts: SvgFacts =
        sanitise(&svg(r##"<rect width="10" height="10" fill="#f00"/>"##)).unwrap();
    assert_eq!((facts.size.width, facts.size.height), (64, 32));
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
    // More than `NODES_LIMIT` nodes.
    let many = "<g/>".repeat(fin_graphics::svg::NODES_LIMIT as usize + 1);
    let why = unsafe_reason(&svg(&many));
    assert!(
        why.contains(&format!("{} nodes", fin_graphics::svg::NODES_LIMIT)),
        "{why}"
    );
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

fn size_of(text: &str) -> (u32, u32) {
    let f = sanitise(text).unwrap_or_else(|e| panic!("{text}: {e:?}"));
    (f.size.width, f.size.height)
}

fn invalid_reason(text: &str) -> String {
    let e = refused(text);
    assert_eq!(e.code, "SVG_INVALID", "{text}: {e:?}");
    e.details["reason"].as_str().unwrap().to_string()
}

/// The size in px (moved from fin-probe with the pre-pass: fin-node parses no SVG).
#[test]
fn sizes_come_from_width_height_and_view_box() {
    let ns = r#"xmlns="http://www.w3.org/2000/svg""#;
    for (attrs, size) in [
        (r#"width="320" height="180""#, (320, 180)),
        (r#"width="100px" height="50.4""#, (100, 50)),
        (r#"viewBox="0 0 640,360""#, (640, 360)),
        (r#"width="200" viewBox="0 0 400 100""#, (200, 50)),
        (r#"height="30" viewBox="-5 -5 40 10""#, (120, 30)),
        (
            r#"width="100%" height="100%" viewBox="0 0 640 360""#,
            (640, 360),
        ),
        (r#"width="50%" viewBox="0 0 640 360""#, (640, 360)),
        (
            r#"width="100%" height="90" viewBox="0 0 640 360""#,
            (160, 90),
        ),
        (r#"width="32768" height="32768""#, (32_768, 32_768)),
    ] {
        assert_eq!(
            size_of(&format!("\u{feff}<!-- c -->\n<svg {ns} {attrs}/>")),
            size,
            "{attrs}"
        );
    }
    // DOCTYPE allowed; no namespace is still an <svg> root.
    let doctype = "<?xml version=\"1.0\"?>\n<!DOCTYPE svg PUBLIC \"-//W3C//DTD SVG 1.1//EN\" \
                   \"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\">\n<svg width=\"8\" height=\"9\"/>";
    assert_eq!(size_of(doctype), (8, 9));
}

#[test]
fn sizes_not_in_px_are_invalid() {
    let ns = r#"xmlns="http://www.w3.org/2000/svg""#;
    for (attrs, reason) in [
        (r#"width="10cm" height="5cm""#, "not in px"),
        (r#"width="100%" height="100%""#, "not in px"),
        (r#"width="-4" height="5""#, "not in px"),
        (r#"viewBox="0 0 0 10""#, "viewBox"),
        ("", "no width and height or viewBox"),
        (r#"width="0.2" height="9""#, "no pixels"),
        (r#"width="100%" height="5""#, "no viewBox"),
        (r#"width="40000" height="8""#, "at most 32768 px"),
    ] {
        let why = invalid_reason(&format!("<svg {ns} {attrs}/>"));
        assert!(why.contains(reason), "{attrs}: {why}");
    }
    assert_eq!(
        invalid_reason("<html><body/></html>"),
        "the XML root is not <svg>"
    );
    assert_eq!(
        invalid_reason(r#"<svg xmlns="urn:x" width="1" height="1"/>"#),
        "the XML root is not <svg>"
    );
}

/// An `<!ENTITY` is refused before any expansion (or any scan): this 30 KB file expands to 150 MB.
#[test]
fn entities_are_refused_before_expansion() {
    let ns = r#"xmlns="http://www.w3.org/2000/svg""#;
    let entity = "a".repeat(30_000);
    let refs = "&a;".repeat(5_000);
    let bomb = format!(
        "<?xml version=\"1.0\"?>\n<!DOCTYPE svg [<!ENTITY a \"{entity}\">]>\n\
         <svg {ns} width=\"8\" height=\"8\"><text>{refs}</text></svg>"
    );
    let started = std::time::Instant::now();
    assert!(unsafe_reason(&bomb).contains("entities"));
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
}

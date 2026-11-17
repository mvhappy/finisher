//! The one SVG conversion (`fin_graphics::svg::convert`, 6D Decision 13): what `media.svgCheck`
//! runs at add and the look runs before it draws. The font families are the ones usvg asks for
//! (after `<use>`, inheritance, style sheets and `inherit`); embedded images are PNG, JPEG or
//! WebP by their bytes and within the pixel limit (`SVG_UNSAFE`). Moved here from fin-probe's
//! sanitiser tests when the conversion left `fin-node` (owner decision 2026-11-15).

use std::sync::Arc;

use fin_graphics::svg::{self, MAX_IMAGE_PIXELS};

const NS: &str = r#"xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink""#;

struct NoFonts;

impl fin_text::FontBytes for NoFonts {
    fn get(&self, _: &str) -> Option<Arc<[u8]>> {
        None
    }
}

fn doc(body: &str) -> String {
    format!(r#"<svg {NS} width="64" height="32" viewBox="0 0 64 32">{body}</svg>"#)
}

fn convert(body: &str) -> Result<svg::Converted, fin_core::CoreError> {
    let text = doc(body);
    svg::on_convert_stack(|| svg::convert(text.as_bytes(), &NoFonts, &[])).expect("no panic")
}

fn fonts(body: &str) -> Vec<String> {
    convert(body).unwrap().fonts
}

fn base64(bytes: &[u8]) -> String {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            out.push(if i <= c.len() {
                A[(n >> (18 - 6 * i) & 63) as usize] as char
            } else {
                '='
            });
        }
    }
    out
}

/// A PNG signature and an `IHDR` claiming `w × h` (enough for its header size; no pixels).
fn png_header(w: u32, h: u32) -> Vec<u8> {
    let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    b.extend_from_slice(&w.to_be_bytes());
    b.extend_from_slice(&h.to_be_bytes());
    b.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
    b
}

fn image_refusal(mime: &str, bytes: &[u8]) -> String {
    let body = format!(
        r#"<image width="4" height="2" href="data:{mime};base64,{}"/>"#,
        base64(bytes)
    );
    let e = convert(&body).err().expect("refused");
    assert_eq!(e.code, "SVG_UNSAFE", "{e:?}");
    e.details["reason"].as_str().unwrap().to_string()
}

#[test]
fn convert_reports_fonts() {
    let all = fonts(
        r#"<style>.t { font-family: 'Styled Face', serif }</style>
           <text font-family="Inter, sans-serif">a</text>
           <g style="font-family: &quot;Roboto Mono&quot;"><text><tspan>b</tspan></text></g>
           <text font-family="monospace">c</text>
           <text>d</text>
           <text class="t" style="font: italic 12px 'Short Hand'">e</text>"#,
    );
    // Named families as usvg resolves them; a list with no named family reports its generic
    // one, and text with none at all usvg's default, `serif`. The sheet's `.t` family loses to
    // the inline `font` shorthand, so it is not used.
    assert_eq!(
        all,
        ["Inter", "Roboto Mono", "Short Hand", "monospace", "serif"]
    );
    assert_eq!(fonts("<text>d</text>"), ["serif"]);
    // No text: no fonts, even with a font-family on a shape.
    assert!(fonts(r#"<rect font-family="Inter" width="1" height="1"/>"#).is_empty());
}

#[test]
fn fonts_are_what_usvg_resolves() {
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

#[test]
fn embedded_images_are_checked_by_their_bytes() {
    // A PNG type over bytes that are not a PNG.
    assert!(image_refusal("image/png", b"not a png at all").contains("PNG, JPEG or WebP"));
    // A type the pre-pass would refuse too.
    assert!(image_refusal("image/gif", b"GIF89a\x01\x00\x01\x00\x00\x00\x00;").contains("PNG"));
    // Past the pixel limit by its header (never decoded).
    let r = image_refusal("image/png", &png_header(9000, 9000));
    assert!(r.contains(&MAX_IMAGE_PIXELS.to_string()), "{r}");
    // An external href is refused here too (defence behind the pre-pass).
    let e = convert(r#"<image width="4" height="2" href="file:///etc/passwd"/>"#)
        .err()
        .expect("refused");
    assert_eq!(e.code, "SVG_UNSAFE", "{e:?}");
}

#[test]
fn entities_and_malformed_documents() {
    let text = format!("<!DOCTYPE svg [<!ENTITY w \"8\">]><svg {NS} width=\"&w;\" height=\"8\"/>");
    let e = svg::convert(text.as_bytes(), &NoFonts, &[]).err().unwrap();
    assert_eq!(e.code, "SVG_UNSAFE");
    let e = svg::convert(b"<svg", &NoFonts, &[]).err().unwrap();
    assert_eq!(e.code, "SVG_INVALID");
    let e = svg::convert(&[0xff, 0xfe], &NoFonts, &[]).err().unwrap();
    assert_eq!(e.code, "SVG_INVALID");
}

/// The check draws the longest side at `MAX_RASTER_SIDE` with the aspect kept (owner default
/// 2026-11-15, re-review of fd583fd4: a 16:9 SVG checks at 4096 × 2304, 44 % less than 4096²).
#[test]
fn largest_raster_keeps_the_aspect() {
    use fin_media::Size;
    let side = svg::MAX_RASTER_SIDE;
    for (intrinsic, want) in [
        (Size::new(1, 1), Size::new(side, side)),
        (Size::new(64, 32), Size::new(side, side / 2)),
        (Size::new(1920, 1080), Size::new(side, 2304)),
        (Size::new(4000, 10), Size::new(side, 11)),
        (Size::new(10, 4000), Size::new(11, side)),
    ] {
        let largest = svg::largest_raster(intrinsic);
        assert_eq!(largest, want, "{intrinsic:?}");
        // A look's raster at a uniform scale is never cut by the clamp to the checked axes while
        // its longer side fits.
        for scale in [0.5, 1.0, 1.9, 37.0, 1e9] {
            let s = svg::raster_size(intrinsic, scale);
            assert!(s.width <= side && s.height <= side);
            let long = s.width.max(s.height);
            if long < side {
                assert!(
                    s.width <= largest.width && s.height <= largest.height,
                    "{intrinsic:?} {scale}: {s:?}"
                );
            }
        }
    }
}

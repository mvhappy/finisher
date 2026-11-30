//! SVG rasters (6D Decision 13, Task 14): loaded with the project's pinned faces only (never a
//! system font), rasterised by resvg at a ladder size, premultiplied. The raster's hash is
//! per architecture and informational (Decision 25): recorded for x86_64 in
//! `tests/golden/svg-x86_64.json` and asserted only under `FIN_ASSERT_ARCH_HASHES=1`.
#![cfg(feature = "svg")]

use std::collections::HashMap;
use std::sync::Arc;

use fin_core::{FontFormat, FontPin, FontSource};
use fin_graphics::svg::{self, MAX_RASTER_SIDE};
use fin_media::Size;
use fin_text::FontBytes;
use sha2::{Digest, Sha256};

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

const SHAPES: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="48" viewBox="0 0 64 48">
  <defs><linearGradient id="g" x1="0" x2="1"><stop offset="0" stop-color="#ff0000"/><stop offset="1" stop-color="#0000ff" stop-opacity="0.5"/></linearGradient></defs>
  <rect width="64" height="20" fill="url(#g)"/>
  <path d="M4 44 L30 24 L56 44 Z" fill="#00aa00" fill-opacity="0.75"/>
  <circle cx="48" cy="30" r="10" fill="none" stroke="#202020" stroke-width="3"/>
</svg>"##;

fn hash(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

fn premultiplied(rgba: &[u8]) -> bool {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3])
}

#[test]
fn raster_hash_per_arch() {
    let tree = svg::load(SHAPES.as_bytes(), &Bytes::default(), &[]).unwrap();
    let size = Size::new(64, 48);
    let a = svg::raster(&tree, size).unwrap();
    assert_eq!(a.len(), 64 * 48 * 4);
    assert!(premultiplied(&a));
    // Red near the left (the gradient's start; no exact values: Decision 25), transparent
    // where nothing is drawn.
    let red = &a[(5 * 64 + 1) * 4..][..4];
    assert!(red[0] > 240 && red[2] < 20 && red[3] > 250, "{red:?}");
    let empty = (30 * 64 + 2) * 4;
    assert_eq!(&a[empty..empty + 4], &[0, 0, 0, 0]);
    // Deterministic on one machine; at twice the size, a different raster.
    assert_eq!(svg::raster(&tree, size).unwrap(), a);
    let twice = svg::raster(&tree, Size::new(128, 96)).unwrap();
    assert_eq!(twice.len(), 128 * 96 * 4);
    let golden: serde_json::Value =
        serde_json::from_str(include_str!("golden/svg-x86_64.json")).unwrap();
    let got = hash(&a);
    println!(
        "svg shapes 64×48 raster ({}): {got}",
        std::env::consts::ARCH
    );
    if std::env::var_os("FIN_ASSERT_ARCH_HASHES").is_some() && cfg!(target_arch = "x86_64") {
        assert_eq!(golden["shapes64x48"].as_str(), Some(got.as_str()));
    }
}

#[test]
fn ladder_quantises_sizes() {
    let intrinsic = Size::new(200, 100);
    let one = svg::raster_size(intrinsic, 1.0);
    assert_eq!(one, intrinsic);
    let step = svg::raster_size(intrinsic, 1.0001);
    for i in 1..=100 {
        let s = 1.0 + 0.1 * f64::from(i) / 100.0;
        assert_eq!(svg::raster_size(intrinsic, s), step, "scale {s}");
    }
    assert_eq!(step, Size::new(221, 111));
    // Never past the side limit.
    let huge = svg::raster_size(intrinsic, 1e6);
    assert_eq!(huge, Size::new(MAX_RASTER_SIDE, MAX_RASTER_SIDE));
}

fn ink(rgba: &[u8]) -> usize {
    rgba.as_chunks::<4>().0.iter().filter(|p| p[3] > 0).count()
}

fn text_svg(family: &str) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="60"><text x="10" y="45" font-size="40" font-family="{family}" fill="#000">abc</text></svg>"##
    )
}

#[test]
fn text_with_pinned_font_only() {
    let sans = fin_testfonts::test_sans();
    let other = fin_testfonts::build(&fin_testfonts::LATIN_BOLD);
    let mut bytes = Bytes::default();
    bytes.0.insert(sha(&sans), sans.clone().into());
    bytes.0.insert(sha(&other), other.clone().into());
    let pins = [pin("TestSans", &sans)];
    // The database holds exactly the pinned faces: one, TestSans; never a system font, and
    // never a face the provider has but no pin names.
    let db = svg::font_db(&bytes, &pins);
    let faces: Vec<_> = db.faces().map(|f| f.families[0].0.clone()).collect();
    assert_eq!(faces, ["TestSans"]);
    // A pinned family draws its glyphs.
    let tree = svg::load(text_svg("TestSans").as_bytes(), &bytes, &pins).unwrap();
    let drawn = svg::raster(&tree, Size::new(200, 60)).unwrap();
    assert!(ink(&drawn) > 500, "ink {}", ink(&drawn));
    assert!(svg::unpinned(&["TestSans".into()], &pins).is_empty());
    // An unpinned family (even one the provider has bytes for) draws nothing: no fallback to
    // another face.
    for family in ["TestLatin", "Arial", "sans-serif", "serif"] {
        let tree = svg::load(text_svg(family).as_bytes(), &bytes, &pins).unwrap();
        let none = svg::raster(&tree, Size::new(200, 60)).unwrap();
        assert_eq!(ink(&none), 0, "{family}");
        assert_eq!(svg::unpinned(&[family.into()], &pins), [family], "{family}");
    }
    // A list with a pinned family falls through to it.
    let tree = svg::load(text_svg("Arial, TestSans").as_bytes(), &bytes, &pins).unwrap();
    assert!(ink(&svg::raster(&tree, Size::new(200, 60)).unwrap()) > 500);
    // A pin whose bytes are not there is not in the database.
    let gone = [pin("Gone", b"no such bytes")];
    assert_eq!(svg::font_db(&bytes, &gone).faces().count(), 0);
}

#[test]
fn external_images_are_never_loaded() {
    // Defence in depth behind the sanitiser: the conversion resolves `data:` PNG/JPEG/WebP
    // only, and refuses anything else as `SVG_UNSAFE` (it is what `media.svgCheck` runs).
    // A fixed path, not `std::env::temp_dir()`: that panics on wasm32-wasip1, and the href is
    // refused before anything is opened, so the file need not exist.
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><image href="/tmp/anything.png" width="8" height="8"/></svg>"#;
    let e = svg::load(svg.as_bytes(), &Bytes::default(), &[]).unwrap_err();
    assert_eq!(e.code, "SVG_UNSAFE", "{e:?}");
    assert!(
        e.details["reason"]
            .as_str()
            .unwrap()
            .contains("external href")
    );
}

#[test]
fn malformed_is_svg_invalid() {
    for bytes in [&b"<svg"[..], b"\xff\xfe", b"<html/>"] {
        let e = svg::load(bytes, &Bytes::default(), &[]).unwrap_err();
        assert_eq!(e.code, "SVG_INVALID", "{e:?}");
    }
    let tree = svg::load(SHAPES.as_bytes(), &Bytes::default(), &[]).unwrap();
    let e = svg::raster(&tree, Size::new(0, 4)).unwrap_err();
    assert_eq!(e.code, "MEDIA_LIMIT", "{e:?}");
}

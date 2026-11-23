//! `svgs.rs`: a cached raster is drawn only while every face it was converted with is still
//! there, as a cold conversion would find it (#130 re-review, R3).
// Tests build fixtures by path (`scripts/clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

use std::time::UNIX_EPOCH;

use fin_core::eval::{ItemKind, SourceRef};
use fin_core::model::Resolution;
use fin_core::{AssetKind, FontFormat, FontSource, Rational};
use fin_media::jobs::{
    LayerReads, MANIFEST_VERSION, ManifestFonts, OriginalFile, RenderManifest, SVG_CHECKS_VERSION,
    SvgChecked, SvgChecks,
};

use super::*;
use crate::media::fonts::Fonts;

/// Text in a pinned family (`TestSans`), white on a dark box.
const TEXT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="32" viewBox="0 0 64 32">
  <rect width="64" height="32" fill="#203040"/>
  <text x="4" y="24" font-size="20" font-family="TestSans" fill="#ffffff">abc</text>
</svg>"##;

fn original(path: &std::path::Path) -> OriginalFile {
    let m = std::fs::metadata(path).unwrap();
    let ns = m.modified().unwrap().duration_since(UNIX_EPOCH).unwrap();
    OriginalFile {
        path: path.to_str().unwrap().into(),
        size: m.len(),
        mtime_ns: ns.as_nanos().to_string(),
        file_id: None,
    }
}

fn layer() -> Layer {
    let mut l: Layer = serde_json::from_value(json!({
        "item": "i1", "kind": "image", "track": "t1", "local": "0",
        "transform": { "position": [0, 0], "scale": [1, 1], "rotation": 0, "anchor": [0.5, 0.5] },
        "crop": { "left": 0, "right": 0, "top": 0, "bottom": 0 },
        "opacity": 1, "blend": "normal"
    }))
    .unwrap();
    l.kind = ItemKind::Image;
    l.source = Some(SourceRef {
        asset: "s".into(),
        time: Rational::zero(),
        r#in: None,
        out: None,
    });
    l
}

/// Pixels of the picture whose red is past 200 (the text), and its part skips.
fn drawn(s: &mut State, ctx: &Ctx<'_>, l: &Layer) -> (usize, Vec<LayerIssue>) {
    let white = match picture(s, ctx, l).unwrap() {
        Picture::Rgba(p) => p
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[0] > 200)
            .count(),
        _ => panic!("an SVG is an RGBA picture"),
    };
    (white, notes(s, l))
}

/// A face whose file is removed after a raster was cached with it (between jobs of a warm
/// worker, or between frames of one preview job) is drawn no more: the warm raster is not
/// reused, and the frame is what a cold conversion draws, its text a part skip `faceMissing`.
#[test]
fn a_cached_raster_needs_its_faces_still_there() {
    let dir = tempfile::tempdir().unwrap();
    let svg = dir.path().join("t.svg");
    std::fs::write(&svg, TEXT).unwrap();
    let sans = fin_testfonts::test_sans();
    let sha256 = fin_fonts::sha256_hex(&sans);
    let cache = dir.path().join("fonts");
    std::fs::create_dir_all(&cache).unwrap();
    std::fs::write(cache.join(&sha256), &sans).unwrap();
    let manifest = RenderManifest {
        version: MANIFEST_VERSION,
        assets: vec![ManifestAsset {
            asset: "s".into(),
            kind: AssetKind::Svg,
            fingerprint: "fp-s".into(),
            original: Some(original(&svg)),
            proxies: Vec::new(),
            refused: None,
        }],
        fonts: Default::default(),
        pcm: Default::default(),
    };
    let fonts = Fonts::new();
    fonts.set(&ManifestFonts {
        cache: Some(cache.to_str().unwrap().into()),
        files: Vec::new(),
    });
    let mut project =
        fin_core::new_project("p1".into(), "p".into(), Rational::from_int(30)).expect("a project");
    project.fonts.pins.insert(
        "TestSans|400|normal".into(),
        FontPin {
            family: "TestSans".into(),
            weight: 400,
            italic: false,
            face: 0,
            sha256: sha256.clone(),
            size: sans.len() as u64,
            format: FontFormat::Ttf,
            scripts: vec!["Latn".into()],
            source: FontSource::Asset { asset: "f".into() },
        },
    );
    let svg_checks = SvgChecks {
        version: SVG_CHECKS_VERSION,
        checks: vec![SvgChecked {
            fingerprint: "fp-s".into(),
            blake3: blake3::hash(TEXT.as_bytes()).to_hex().to_string(),
            raster: fin_graphics::svg::largest_raster(Size::new(64, 32)),
            faces: vec![SvgFace {
                sha256: sha256.clone(),
                face: 0,
            }],
            faces_refused: None,
        }],
    };
    let template_checks = Default::default();
    let ctx = Ctx {
        manifest: &manifest,
        confine: None,
        fonts: &fonts,
        project: &project,
        reads: LayerReads::Originals,
        svg_checks: &svg_checks,
        template_checks: &template_checks,
        out: Size::new(640, 360),
        frame: Resolution {
            width: 1920,
            height: 1080,
        },
    };
    let (l, mut warm) = (layer(), State::default());
    let (white, skips) = drawn(&mut warm, &ctx, &l);
    assert!(white > 1000, "{white}");
    assert!(skips.is_empty(), "{skips:?}");
    // Drawn again from the cache while the face is there, reading no font file.
    let read = fonts.files_read();
    assert_eq!(drawn(&mut warm, &ctx, &l), (white, Vec::new()));
    assert_eq!(fonts.files_read(), read, "a warm hit reads no font file");
    std::fs::remove_file(cache.join(&sha256)).unwrap();
    let cold = drawn(&mut State::default(), &ctx, &l);
    assert_eq!(cold.0, 0);
    assert_eq!(cold.1.len(), 1, "{:?}", cold.1);
    assert_eq!(cold.1[0].details["why"], "faceMissing", "{:?}", cold.1);
    assert_eq!(drawn(&mut warm, &ctx, &l), cold);
}

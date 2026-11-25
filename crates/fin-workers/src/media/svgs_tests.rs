//! `svgs.rs`: a cached raster is drawn only while every face it was converted with is still
//! there, as a cold conversion would find it (#130 re-review, R3), and a warm hit converts
//! nothing (#584: no font file read, no faces made), faceless rasters included.
// Tests build fixtures by path (`scripts/clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

use std::time::UNIX_EPOCH;

use fin_core::eval::{ItemKind, SourceRef};
use fin_core::model::Resolution;
use fin_core::{AssetKind, FontFormat, FontSource, Rational};
use fin_media::jobs::{
    Bound, BoundFile, InputBinding, InputName, LayerReads, MANIFEST_VERSION, ManifestFonts,
    RenderManifest, SVG_CHECKS_VERSION, SvgChecked, SvgChecks, TemplateChecks,
};

use super::*;
use crate::media::bound::Inputs;
use crate::media::fonts::Fonts;

/// Text in a pinned family (`TestSans`), white on a dark box.
const TEXT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="32" viewBox="0 0 64 32">
  <rect width="64" height="32" fill="#203040"/>
  <text x="4" y="24" font-size="20" font-family="TestSans" fill="#ffffff">abc</text>
</svg>"##;

fn original(path: &std::path::Path) -> BoundFile {
    let m = std::fs::metadata(path).unwrap();
    let ns = m.modified().unwrap().duration_since(UNIX_EPOCH).unwrap();
    BoundFile {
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

/// An SVG asset `s` with text in `TestSans`, checked with its face, which the project pins and
/// the font cache holds.
struct Fx {
    dir: tempfile::TempDir,
    sha256: String,
    manifest: RenderManifest,
    inputs: Inputs,
    fonts: Fonts,
    project: Project,
    svg_checks: SvgChecks,
    template_checks: TemplateChecks,
}

impl Fx {
    fn new() -> Fx {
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
                input: InputName::asset("s").unwrap(),
                proxies: Vec::new(),
            }],
            fonts: Default::default(),
            pcm: Default::default(),
        };
        let mut b = InputBinding::new();
        b.inputs.insert(
            InputName::asset("s").unwrap(),
            Bound::Present(original(&svg)),
        );
        b.inputs.insert(
            InputName::fonts(),
            Bound::PresentDir {
                dir: cache.to_str().unwrap().into(),
            },
        );
        let inputs = Inputs::of(b);
        let fonts = Fonts::new();
        fonts.set(
            &ManifestFonts {
                cache_input: Some(InputName::fonts()),
                files: Vec::new(),
            },
            &inputs,
        );
        let mut project = fin_core::new_project("p1".into(), "p".into(), Rational::from_int(30))
            .expect("a project");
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
        Fx {
            dir,
            sha256,
            manifest,
            inputs,
            fonts,
            project,
            svg_checks,
            template_checks: Default::default(),
        }
    }

    fn ctx(&self) -> Ctx<'_> {
        Ctx {
            manifest: &self.manifest,
            inputs: &self.inputs,
            fonts: &self.fonts,
            project: &self.project,
            reads: LayerReads::Originals,
            svg_checks: &self.svg_checks,
            template_checks: &self.template_checks,
            template_sizes: None,
            out: Size::new(640, 360),
            frame: Resolution {
                width: 1920,
                height: 1080,
            },
        }
    }

    fn font_file(&self) -> std::path::PathBuf {
        self.dir.path().join("fonts").join(&self.sha256)
    }
}

/// A face whose file is removed after a raster was cached with it (between jobs of a warm
/// worker, or between frames of one preview job) is drawn no more: the warm raster is not
/// reused, and the frame is what a cold conversion draws, its text a part skip `faceMissing`.
/// A warm hit makes no faces (#584: `look_faces` is skipped, not only the font files' reads).
#[test]
fn a_cached_raster_needs_its_faces_still_there() {
    let fx = Fx::new();
    let ctx = fx.ctx();
    let (l, mut warm) = (layer(), State::default());
    let (white, skips) = drawn(&mut warm, &ctx, &l);
    assert!(white > 1000, "{white}");
    assert!(skips.is_empty(), "{skips:?}");
    assert_eq!(warm.faces_made, 1);
    // Drawn again from the cache while the face is there, reading no font file, making no faces.
    let read = fx.fonts.files_read();
    assert_eq!(drawn(&mut warm, &ctx, &l), (white, Vec::new()));
    assert_eq!(fx.fonts.files_read(), read, "a warm hit reads no font file");
    assert_eq!(warm.faces_made, 1, "a warm hit makes no faces");
    std::fs::remove_file(fx.font_file()).unwrap();
    let cold = drawn(&mut State::default(), &ctx, &l);
    assert_eq!(cold.0, 0);
    assert_eq!(cold.1.len(), 1, "{:?}", cold.1);
    assert_eq!(cold.1[0].details["why"], "faceMissing", "{:?}", cold.1);
    assert_eq!(drawn(&mut warm, &ctx, &l), cold);
    assert_eq!(warm.faces_made, 2);
}

/// A layer whose check's face has no bytes here draws faceless, and its next frame is a cache
/// hit (#584: a faceless raster was never reused, so such a layer re-prepared and re-rasterised
/// every frame); once the face's bytes are back, the text is drawn again.
#[test]
fn a_faceless_raster_is_reused_while_a_face_is_missing() {
    let fx = Fx::new();
    let sans = std::fs::read(fx.font_file()).unwrap();
    std::fs::remove_file(fx.font_file()).unwrap();
    let ctx = fx.ctx();
    let (l, mut warm) = (layer(), State::default());
    let first = drawn(&mut warm, &ctx, &l);
    assert_eq!(first.0, 0);
    assert_eq!(first.1[0].details["why"], "faceMissing", "{:?}", first.1);
    assert_eq!(warm.faces_made, 1);
    assert_eq!(drawn(&mut warm, &ctx, &l), first);
    assert_eq!(warm.faces_made, 1, "the second frame is a cache hit");
    std::fs::write(fx.font_file(), sans).unwrap();
    let (white, skips) = drawn(&mut warm, &ctx, &l);
    assert!(white > 1000, "{white}");
    assert!(skips.is_empty(), "{skips:?}");
    assert_eq!(warm.faces_made, 2);
}

/// A raster records the faces it was drawn with, not what the font sources held a moment
/// before (#584 review): a pinned face whose bytes are here but load as no face (bytes that are
/// no font) draws a faceless raster, which is never served as faced.
#[test]
fn a_raster_is_faced_only_when_its_faces_loaded() {
    let mut fx = Fx::new();
    let junk = b"these bytes are not a font".to_vec();
    let sha = fin_fonts::sha256_hex(&junk);
    std::fs::write(fx.dir.path().join("fonts").join(&sha), &junk).unwrap();
    let pin = fx
        .project
        .fonts
        .pins
        .get_mut("TestSans|400|normal")
        .unwrap();
    (pin.sha256, pin.size) = (sha.clone(), junk.len() as u64);
    fx.svg_checks.checks[0].faces[0] = SvgFace {
        sha256: sha,
        face: 0,
    };
    let (l, mut warm) = (layer(), State::default());
    let (white, _) = drawn(&mut warm, &fx.ctx(), &l);
    assert_eq!(white, 0, "no face loads, the text draws nothing");
    assert_eq!(warm.rasters.len(), 1);
    assert!(
        !warm.rasters[0].here,
        "drawn with no face: not a faced raster"
    );
}

/// A check face the job's snapshot no longer pins (here `TestHan`'s, the text's `TestSans` still
/// pinned with its bytes here) drops the faces: the text draws nothing, `TestSans` a part skip
/// `otherFaces`, retryable (#584: the host starts the check of the faces now pinned; it was
/// `faceMissing`), and a warm hit after the pin's removal makes no faces.
#[test]
fn a_check_face_no_longer_pinned_is_other_faces() {
    let mut fx = Fx::new();
    let han = fin_testfonts::test_han();
    let han_sha = fin_fonts::sha256_hex(&han);
    std::fs::write(fx.dir.path().join("fonts").join(&han_sha), &han).unwrap();
    let mut pin = fx.project.fonts.pins["TestSans|400|normal"].clone();
    (pin.family, pin.sha256, pin.size) = ("TestHan".into(), han_sha.clone(), han.len() as u64);
    fx.project
        .fonts
        .pins
        .insert("TestHan|400|normal".into(), pin);
    fx.svg_checks.checks[0].faces.push(SvgFace {
        sha256: han_sha,
        face: 0,
    });
    let (l, mut warm) = (layer(), State::default());
    assert_eq!(drawn(&mut warm, &fx.ctx(), &l).1, Vec::new());
    fx.project.fonts.pins.remove("TestHan|400|normal");
    let (white, skips) = drawn(&mut warm, &fx.ctx(), &l);
    assert_eq!(white, 0);
    assert_eq!(skips.len(), 1, "{skips:?}");
    assert_eq!(
        skips[0].details["families"],
        json!(["TestSans"]),
        "{skips:?}"
    );
    assert_eq!(skips[0].details["why"], "otherFaces", "{skips:?}");
    assert_eq!(skips[0].details["retryable"], true, "{skips:?}");
    let made = warm.faces_made;
    assert_eq!(drawn(&mut warm, &fx.ctx(), &l), (white, skips));
    assert_eq!(warm.faces_made, made, "a warm hit after the pin's removal");
}

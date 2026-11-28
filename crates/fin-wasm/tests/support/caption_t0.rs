//! The caption half of the raster tests (#860): the compositor's caption pictures against the
//! look worker's call, and the golden the Node run reads (`FIN_RASTERS_BLESS=1` rewrites it).

use std::path::Path;
use std::sync::Arc;

use fin_captions::{CaptionRaster, RasterCache, Scaled};
use fin_compositor::{Picture, caption_quads};
use fin_core::eval::Layer;
use fin_core::{CoreError, ItemBody, Project, Rational, Resolution, upcast_snapshot};
use fin_fonts::{FontCache, sha256_hex};
use fin_media::Size;
use fin_text::FontBytes;
use fin_wasm::core::captions::{self, Captions};
use fin_wasm::core::fonts::FetchedFonts;
use fin_wasm::core::session::Session;
use serde_json::{Value, json};

const CORPUS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../fin-core/tests/eval_corpus/projects"
);
const GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/captions.json");

/// The 4C caption cases (`frames` their own) with every pin moved to a generated test font.
const CASES: [&str; 2] = ["17-captions", "22-caption-animation"];

/// The output sizes and layer transforms drawn: the frame's own size; half of it; half of it
/// with the layer enlarged 1.5× (the raster ladder) at half opacity (scaled words drawn inline).
/// A layer's scale and opacity, set over the plan's.
type Transform = Option<(f64, f64)>;
/// A case's pinned project, its frames and its font files (SHA-256, bytes).
type Pinned = (Value, Vec<String>, Vec<(String, Vec<u8>)>);

const VARIANTS: [([u32; 2], Transform); 3] = [
    ([1080, 1920], None),
    ([540, 960], None),
    ([540, 960], Some((1.5, 0.5))),
];

fn fonts_of(key: &str) -> Vec<u8> {
    if key.starts_with("Noto Sans Hebrew") {
        fin_testfonts::test_rtl()
    } else {
        fin_testfonts::test_sans()
    }
}

/// Case `name`'s project with its pins on the test fonts, its frames, and the font files.
fn pinned(name: &str) -> Pinned {
    let path = Path::new(CORPUS).join(format!("{name}.json"));
    let case: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut project = case["project"].clone();
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let keys: Vec<String> = project["fonts"]["pins"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    for key in keys {
        let bytes = fonts_of(&key);
        let sha = sha256_hex(&bytes);
        let pin = &mut project["fonts"]["pins"][&key];
        pin["sha256"] = json!(sha);
        pin["size"] = json!(bytes.len());
        if !files.iter().any(|(s, _)| *s == sha) {
            files.push((sha, bytes));
        }
    }
    let frames = case["frames"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t.as_str().unwrap().to_string())
        .collect();
    (project, frames, files)
}

/// fin-text's bytes over the server's font cache, as the look's worker reads them.
struct CacheBytes(FontCache);

impl FontBytes for CacheBytes {
    fn get(&self, sha256: &str) -> Option<Arc<[u8]>> {
        self.0.get(sha256)
    }
}

/// The look worker's caption call, copied (fin-wasm cannot link fin-workers): `captions_src.rs`
/// `draw` and `raster_scale` over the job's snapshot, its measurer and its bytes.
mod worker {
    use super::*;

    pub fn scale(frame: Resolution, out: Size, l: &Layer) -> f64 {
        let (fw, fh) = (
            f64::from(frame.width.max(1)),
            f64::from(frame.height.max(1)),
        );
        let base = (f64::from(out.width) / fw).max(f64::from(out.height) / fh);
        let own = l.transform.scale[0].abs().max(l.transform.scale[1].abs());
        let mut step = 1.0;
        while step < own && base * step < fin_captions::MAX_SCALE {
            step *= 1.1;
        }
        (base * step).min(fin_captions::MAX_SCALE)
    }

    pub fn draw(
        project: &Project,
        l: &Layer,
        frame: Resolution,
        out: Size,
        m: &fin_text::Measurer,
        bytes: &dyn FontBytes,
        cache: &mut RasterCache,
    ) -> Result<(Arc<CaptionRaster>, f64), CoreError> {
        let caption = l.caption.as_ref().unwrap();
        let (block, duration) = project
            .timelines
            .iter()
            .flat_map(|t| &t.tracks)
            .flat_map(|t| &t.items)
            .find(|i| i.id == l.item)
            .and_then(|i| match &i.body {
                ItemBody::Caption { block } => Some((block, i.duration)),
                _ => None,
            })
            .unwrap();
        let req = fin_core::captions::caption_request(project, block, duration, frame).unwrap();
        let shaped = fin_captions::shaped_text(m.shape(&req)?)?;
        let s = scale(frame, out, l);
        let mode = if caption_quads(l) {
            Scaled::Quads
        } else {
            Scaled::Inline
        };
        Ok((cache.get_with(caption, &shaped, bytes, s, mode)?, s))
    }
}

fn blake3(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

/// A `Part` picture's raster bytes, size, display and rect.
fn part(p: Picture<'_>) -> (Vec<u8>, Size, Size, [f64; 4]) {
    let Picture::Part(p) = p else {
        panic!("a caption's picture is a part")
    };
    let r = p.rect;
    (
        p.raster.data.to_vec(),
        p.raster.size,
        p.raster.display,
        [r.x, r.y, r.width, r.height],
    )
}

fn layer_variant(l: &Layer, v: Option<(f64, f64)>) -> Layer {
    let mut l = l.clone();
    if let Some((scale, opacity)) = v {
        l.transform.scale = [scale, scale];
        l.opacity = opacity;
    }
    l
}

pub fn run() {
    let mut entries = Vec::new();
    let mut projects = Vec::new();
    let (mut quads, mut inline, mut empty) = (0, 0, 0);
    for name in CASES {
        let (project_json, frames, files) = pinned(name);
        let project: Project = upcast_snapshot(project_json.clone()).unwrap();
        let dir = tempfile::tempdir().unwrap();
        for (sha, bytes) in &files {
            std::fs::write(dir.path().join(sha), bytes).unwrap();
        }
        let bytes = Arc::new(CacheBytes(FontCache::open_read_only(dir.path())));
        let native = fin_text::Measurer::new(bytes.clone());
        let mut fetched = FetchedFonts::new();
        for (sha, b) in &files {
            fetched.insert(sha, b.clone()).unwrap();
        }
        let mut s = Session::from_snapshot(&serde_json::to_string(&project_json).unwrap(), 1, None)
            .unwrap();
        s.set_fonts(fetched.clone());
        let mut src = Captions::default();
        src.set_fonts(fetched.clone());
        let mut cache = RasterCache::new(fin_captions::CACHE_BYTES);
        for t in &frames {
            let plan = s.frame("tl1", t.parse::<Rational>().unwrap()).unwrap();
            // Across the wire: the session's answer as JSON, read back by the compositor.
            let wire = serde_json::to_string(&captions::requests(s.drawn(), &plan)).unwrap();
            let requests = captions::parse_requests(&wire).unwrap();
            src.set_requests(requests.clone());
            for l in plan.layers.iter().filter(|l| l.caption.is_some()) {
                assert!(
                    l.caption.as_ref().unwrap().layout.is_some(),
                    "{name} t={t}: measured"
                );
                for (out, v) in VARIANTS {
                    let out = Size::new(out[0], out[1]);
                    let l = layer_variant(l, v);
                    let at = format!("{name} t={t} {} {out:?} {v:?}", l.item);
                    src.nest(plan.resolution, out);
                    let (want, scale) = worker::draw(
                        &project,
                        &l,
                        plan.resolution,
                        out,
                        &native,
                        &*bytes,
                        &mut cache,
                    )
                    .unwrap();
                    let (data, size, display, rect) = part(src.picture(&l).unwrap());
                    let frame = Size::new(plan.resolution.width, plan.resolution.height);
                    assert_eq!(display, frame, "{at}: the base box is the frame");
                    if want.size.width == 0 || want.size.height == 0 {
                        // Nothing drawn (every word faded out): one transparent texel.
                        assert_eq!((size, &data[..]), (Size::new(1, 1), &[0u8; 4][..]), "{at}");
                        let one = 1.0 / scale;
                        assert_eq!(rect, [want.origin[0], want.origin[1], one, one], "{at}");
                        empty += 1;
                    } else {
                        assert_eq!(
                            (size.width, size.height),
                            (want.size.width, want.size.height),
                            "{at}"
                        );
                        assert!(
                            data == want.rgba8,
                            "{at}: the block's bytes are the worker's"
                        );
                        let w = f64::from(want.size.width) / scale;
                        let h = f64::from(want.size.height) / scale;
                        assert_eq!(rect, [want.origin[0], want.origin[1], w, h], "{at}");
                    }
                    let words = &l.caption.as_ref().unwrap().words;
                    let mut quad_hashes = Vec::new();
                    for (i, q) in want.quads.iter().enumerate() {
                        let (qd, qs, _, qr) = part(src.quad(&l, i).expect("each quad"));
                        assert!(qd == q.rgba8, "{at}: quad {i}");
                        assert_eq!((qs.width, qs.height), (q.size.width, q.size.height));
                        assert_eq!(qr, q.placed(words[q.word].scale), "{at}: quad {i} placed");
                        quad_hashes.push(json!(blake3(&q.rgba8)));
                    }
                    assert!(
                        src.quad(&l, want.quads.len()).is_none(),
                        "{at}: no more quads"
                    );
                    let mode = captions::mode(&l);
                    // The uncached raster (`rasterCaption`, the Node run's) is the same.
                    let fresh = captions::raster(
                        l.caption.as_ref().unwrap(),
                        &requests[&l.item],
                        &fetched,
                        scale,
                        mode,
                    )
                    .unwrap();
                    assert!(
                        fresh == *want,
                        "{at}: the uncached raster is the cached one"
                    );
                    if !want.quads.is_empty() {
                        quads += 1;
                    }
                    if mode == Scaled::Inline && words.iter().any(|w| w.scale != 1.0) {
                        inline += 1;
                    }
                    entries.push(json!({
                        "case": name,
                        "t": t,
                        "item": l.item,
                        "out": [out.width, out.height],
                        "transform": v.map(|(s, o)| json!({ "scale": s, "opacity": o })),
                        "scale": scale,
                        "quads": mode == Scaled::Quads,
                        "width": want.size.width,
                        "height": want.size.height,
                        "origin": want.origin,
                        "blake3": blake3(&want.rgba8),
                        "quadHashes": quad_hashes,
                    }));
                }
            }
        }
        assert!(src.cache_bytes() <= captions::CACHE_BYTES);
        projects.push(json!({ "case": name, "timeline": "tl1", "project": project_json }));
    }
    assert!(
        entries.len() >= 30,
        "the cases draw captions ({})",
        entries.len()
    );
    assert!(quads > 0, "a pop is drawn as quads");
    assert!(
        empty < entries.len() / 2,
        "most frames draw ({empty} empty)"
    );
    assert!(
        inline > 0,
        "a scaled word is drawn inline under half opacity"
    );
    let doc = json!({
        "version": 1,
        "note": "#860: written by `FIN_RASTERS_BLESS=1 cargo test -p fin-wasm --test rasters`; the 4C caption cases with their pins on the generated test fonts (the files are `fonts.json`'s), and each caption raster's BLAKE3 of the premultiplied RGBA8 (T0: every architecture and wasm32)",
        "cases": projects,
        "rasters": entries,
    });
    if std::env::var_os("FIN_RASTERS_BLESS").is_some() {
        assert!(
            std::env::var_os("CI").is_none(),
            "FIN_RASTERS_BLESS is refused under CI"
        );
        std::fs::write(GOLDEN, serde_json::to_string_pretty(&doc).unwrap() + "\n").unwrap();
    }
    let want: Value = serde_json::from_str(
        &std::fs::read_to_string(GOLDEN)
            .expect("tests/golden/captions.json (FIN_RASTERS_BLESS=1 writes it)"),
    )
    .unwrap();
    assert!(
        doc == want,
        "tests/golden/captions.json is stale: FIN_RASTERS_BLESS=1 after review"
    );
}

pub fn issues_and_budget() {
    let (project_json, _, files) = pinned("17-captions");
    let mut fetched = FetchedFonts::new();
    for (sha, b) in &files {
        fetched.insert(sha, b.clone()).unwrap();
    }
    let mut s =
        Session::from_snapshot(&serde_json::to_string(&project_json).unwrap(), 1, None).unwrap();
    s.set_fonts(fetched.clone());
    let plan = s.frame("tl1", "1/4".parse().unwrap()).unwrap();
    let l = plan.layers.iter().find(|l| l.caption.is_some()).unwrap();
    let requests = captions::requests(s.drawn(), &plan);
    assert!(requests.contains_key(&l.item));
    let out = Size::new(1080, 1920);

    // No request given: not drawn yet (what the compositor answered before #860).
    let mut src = Captions::default();
    src.set_fonts(fetched.clone());
    src.nest(plan.resolution, out);
    let e = src.picture(l).err().unwrap();
    assert_eq!(
        (e.code.as_str(), &e.details["reason"]),
        ("LAYER_UNAVAILABLE", &json!("notYet"))
    );
    assert!(src.quad(l, 0).is_none());

    // A request but no fonts: unmeasured, the files missing by SHA-256.
    let mut bare = Captions::default();
    bare.set_requests(requests.clone());
    bare.nest(plan.resolution, out);
    let e = bare.picture(l).err().unwrap();
    assert_eq!(e.code, "CAPTIONS_UNMEASURED", "{e:?}");
    assert_eq!(e.details["reason"], "fontMissing");
    assert_eq!(e.details["items"], json!([l.item]));
    assert!(!e.details["keys"].as_array().unwrap().is_empty());

    // A caption the plan left unmeasured: the plan's reason and keys.
    let mut unmeasured = l.clone();
    let c = unmeasured.caption.as_mut().unwrap();
    c.layout = None;
    c.unmeasured = Some(fin_core::eval::Unmeasured {
        reason: fin_core::eval::UnmeasuredReason::FontMissing,
        keys: vec!["Inter|700|normal".into()],
    });
    src.set_requests(requests.clone());
    let e = src.picture(&unmeasured).err().unwrap();
    assert_eq!(e.code, "CAPTIONS_UNMEASURED");
    assert_eq!(e.details["keys"], json!(["Inter|700|normal"]));
    assert!(
        captions::requests(
            s.drawn(),
            &fin_core::eval::FramePlan {
                layers: vec![unmeasured],
                ..plan.clone()
            }
        )
        .is_empty(),
        "an unmeasured caption has no request"
    );

    // Requests that are not the session's answer: refused.
    let e = captions::parse_requests("[1]").unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["what"]),
        ("INVALID_FORMAT", &json!("captionRequests"))
    );

    // The budget: bitmaps past it are let go, oldest first; one past the whole budget is drawn
    // and not kept.
    let mut small = Captions::new(600 * 1024);
    small.set_fonts(fetched.clone());
    small.set_requests(requests.clone());
    for (w, h) in [(1080, 1920), (540, 960), (720, 1280), (2160, 3840)] {
        small.nest(plan.resolution, Size::new(w, h));
        assert!(matches!(small.picture(l), Ok(Picture::Part(_))));
        assert!(small.cache_bytes() <= 600 * 1024, "{}", small.cache_bytes());
    }
    let mut none = Captions::new(0);
    none.set_fonts(fetched);
    none.set_requests(requests);
    none.nest(plan.resolution, out);
    assert!(matches!(none.picture(l), Ok(Picture::Part(_))));
    assert_eq!(none.cache_bytes(), 0);
}

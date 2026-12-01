//! The caption half of the raster tests (#860): the compositor's caption pictures against the
//! look worker's call, and the golden the Node run reads (`FIN_RASTERS_BLESS=1` rewrites it).

use std::path::Path;
use std::sync::Arc;

use fin_captions::{CaptionRaster, RasterCache, Scaled};
use fin_compositor::group::target_size;
use fin_compositor::{Picture, caption_quads};
use fin_core::eval::{FramePlan, Layer};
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

/// The 4C caption cases (`frames` their own) with every pin moved to a generated test font, and
/// [`NESTING`].
const CASES: [&str; 3] = ["17-captions", "22-caption-animation", NESTING];

/// `17-captions` with captions where the compositor draws them besides the frame's own layers
/// (B1, B2 of the #860 review): in a nested timeline of another resolution (`capn`), in the
/// frame's track matte (`capm`) and in the nested instance's (`capnm`), each matte a muted video
/// track a clip's mask reads (eval builds mattes from video tracks only).
const NESTING: &str = "captions-nested-mattes";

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
    if name == NESTING {
        let (mut project, _, files) = pinned("17-captions");
        nesting(&mut project);
        return (project, vec!["1/4".into(), "2".into()], files);
    }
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

/// [`NESTING`] built on `17-captions`' project (its `cap1` copied under other ids).
fn nesting(project: &mut Value) {
    let tl1 = &mut project["timelines"][0];
    let caption = |id: &str| {
        let mut c = tl1["tracks"][1]["items"][0].clone();
        assert_eq!(c["id"], "cap1");
        c["id"] = json!(id);
        c
    };
    let matte = |id: &str| json!([{ "id": id, "source": { "kind": "track", "track": format!("t-{id}"), "channel": "alpha" } }]);
    let muted = |mask: &str, item: Value| json!({ "id": format!("t-{mask}"), "kind": "video", "name": "M", "mute": true, "items": [item] });
    let (capn, capm, capnm) = (caption("capn"), caption("capm"), caption("capnm"));
    tl1["tracks"][0]["items"][0]["masks"] = matte("mk1");
    let tracks = tl1["tracks"].as_array_mut().unwrap();
    tracks.push(muted("mk1", capm));
    tracks.push(
        json!({ "id": "tn", "kind": "video", "name": "N", "items": [{
        "id": "n1", "start": "0", "duration": "8", "kind": "nested", "timeline": "tl2",
        "sourceIn": "0",
    }] }),
    );
    let clip = json!({
        "id": "c21", "start": "0", "duration": "8", "kind": "clip", "asset": "a1", "sourceIn": "0",
        "masks": matte("mk2"),
    });
    project["timelines"].as_array_mut().unwrap().push(json!({
        "id": "tl2", "name": "tl2", "rate": "30",
        "resolution": { "width": 1920, "height": 1080 },
        "tracks": [
            { "id": "t21", "kind": "video", "name": "V", "items": [clip] },
            { "id": "t22", "kind": "caption", "name": "C", "items": [capn] },
            muted("mk2", capnm),
        ],
    }));
}

/// Every caption layer of `plan` drawn at `out` as the compositor's walk meets it, with the frame
/// and size the walk is in there (what `PictureProvider::nest` says): the frame's layers and track
/// mattes at the plan's resolution and `out`; a nested group's children and mattes at its
/// timeline's resolution and its target's size (`fin_compositor::group`).
fn drawn(plan: &FramePlan, out: Size) -> Vec<(Layer, Resolution, Size)> {
    fn walk(
        layers: &[Layer],
        mattes: &std::collections::BTreeMap<String, Vec<Layer>>,
        at: (Resolution, Size),
        root: (Resolution, Size),
        found: &mut Vec<(Layer, Resolution, Size)>,
    ) {
        for l in std::iter::once(layers)
            .chain(mattes.values().map(Vec::as_slice))
            .flatten()
        {
            if let (Some(n), Some(children)) = (&l.nested, &l.children) {
                let size = target_size(n.resolution, root.0, root.1);
                walk(children, &n.mattes, (n.resolution, size), root, found);
            }
            if l.caption.is_some() {
                found.push((l.clone(), at.0, at.1));
            }
        }
    }
    let mut found = Vec::new();
    let root = (plan.resolution, out);
    walk(&plan.layers, &plan.mattes, root, root, &mut found);
    found
}

/// fin-text's bytes over the server's font cache, as the look's worker reads them.
struct CacheBytes(FontCache);

impl FontBytes for CacheBytes {
    fn get(&self, sha256: &str) -> Option<Arc<[u8]>> {
        self.0.get(sha256)
    }
}

/// The look worker's caption call, copied (fin-wasm cannot link fin-workers): `captions_src.rs`
/// `draw` over the job's snapshot, its measurer and its bytes; its scale and placement are
/// `fin_captions`' (`raster_scale`, `CaptionRaster::shown`), which both link.
mod worker {
    use super::*;

    /// `raster_scale`: the one definition both call (`fin_captions::raster_scale`).
    pub fn scale(frame: Resolution, out: Size, l: &Layer) -> f64 {
        let out = fin_captions::Size {
            width: out.width,
            height: out.height,
        };
        fin_captions::raster_scale(frame, out, l.transform.scale)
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
            for (o, v) in VARIANTS {
                for (l, frame, out) in drawn(&plan, Size::new(o[0], o[1])) {
                    assert!(
                        l.caption.as_ref().unwrap().layout.is_some(),
                        "{name} t={t}: measured"
                    );
                    let l = layer_variant(&l, v);
                    let at = format!("{name} t={t} {} {out:?} {v:?}", l.item);
                    src.nest(frame, out);
                    let (want, scale) =
                        worker::draw(&project, &l, frame, out, &native, &*bytes, &mut cache)
                            .unwrap();
                    let (data, size, display, rect) = part(src.picture(&l).unwrap());
                    let frame = Size::new(frame.width, frame.height);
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
                    let mut entry = json!({
                        "t": t,
                        "item": l.item,
                        "out": [out.width, out.height],
                        "scale": scale,
                        "quads": mode == Scaled::Quads,
                        "width": want.size.width,
                        "height": want.size.height,
                        "origin": want.origin,
                        "blake3": blake3(&want.rgba8),
                    });
                    if !quad_hashes.is_empty() {
                        entry["quadHashes"] = json!(quad_hashes);
                        // Each quad's word, placement and size: the Node run checks them too.
                        entry["quadMeta"] = json!(want
                            .quads
                            .iter()
                            .map(|q| json!({ "word": q.word, "rect": q.rect, "centre": q.centre, "width": q.size.width, "height": q.size.height }))
                            .collect::<Vec<_>>());
                    }
                    if let Some((s, _)) = v {
                        // The variant's layer scale (the Node run computes the raster scale).
                        entry["layerScale"] = json!(s);
                    }
                    entries.push((name, entry));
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
    // The nested timeline's caption and both mattes' are drawn (they were `notYet` before).
    for item in ["capn", "capm", "capnm"] {
        assert!(
            entries
                .iter()
                .any(|(_, e)| e["item"] == item && e["width"] != 0),
            "{item} is drawn"
        );
    }
    let note = "#860: written by `FIN_RASTERS_BLESS=1 cargo test -p fin-wasm --test rasters`; the 4C caption cases (and one with nested and matte captions) with their pins on the generated test fonts (the files are `fonts.json`'s), and each caption raster's BLAKE3 of the premultiplied RGBA8 at the instance's output size `out` (T0: every architecture and wasm32)";
    let text = golden_text(note, &projects, &entries);
    if std::env::var_os("FIN_RASTERS_BLESS").is_some() {
        assert!(
            std::env::var_os("CI").is_none(),
            "FIN_RASTERS_BLESS is refused under CI"
        );
        std::fs::write(GOLDEN, &text).unwrap();
    }
    let want = std::fs::read_to_string(GOLDEN)
        .expect("tests/golden/captions.json (FIN_RASTERS_BLESS=1 writes it)");
    assert!(
        text == want,
        "tests/golden/captions.json is stale: FIN_RASTERS_BLESS=1 after review"
    );
}

/// The golden as written: JSON with one case and one raster a line (small, and diffs by entry),
/// the rasters by case.
fn golden_text(note: &str, projects: &[Value], entries: &[(&str, Value)]) -> String {
    let lines = |v: &mut dyn Iterator<Item = &Value>| {
        v.map(|e| serde_json::to_string(e).unwrap())
            .collect::<Vec<_>>()
            .join(",\n")
    };
    let by_case: Vec<String> = CASES
        .iter()
        .map(|case| {
            let mut of = entries.iter().filter(|(c, _)| c == case).map(|(_, e)| e);
            format!("{}: [\n{}\n]", json!(case), lines(&mut of))
        })
        .collect();
    format!(
        "{{\"version\": 1, \"note\": {},\n\"cases\": [\n{}\n],\n\"rasters\": {{\n{}\n}}}}\n",
        json!(note),
        lines(&mut projects.iter()),
        by_case.join(",\n")
    )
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
    none.set_fonts(fetched.clone());
    none.set_requests(requests.clone());
    none.nest(plan.resolution, out);
    assert!(matches!(none.picture(l), Ok(Picture::Part(_))));
    assert_eq!(none.cache_bytes(), 0);

    // A request built before a text edit (the session answered for the plan before it): the
    // worker's shaping is not the new plan's layout, `PLAN_MISMATCH`, the layer's skip.
    let mut edited = project_json.clone();
    let word = &mut edited["timelines"][0]["tracks"][1]["items"][0]["words"][0]["text"];
    assert_eq!(*word, "Hello");
    *word = json!("Hi");
    let mut after =
        Session::from_snapshot(&serde_json::to_string(&edited).unwrap(), 1, None).unwrap();
    after.set_fonts(fetched.clone());
    let plan2 = after.frame("tl1", "1/4".parse().unwrap()).unwrap();
    let l2 = plan2.layers.iter().find(|x| x.item == l.item).unwrap();
    assert_ne!(l2.caption, l.caption, "the edit changes the plan");
    let mut stale = Captions::default();
    stale.set_fonts(fetched.clone());
    stale.set_requests(requests.clone());
    stale.nest(plan2.resolution, out);
    let e = stale.picture(l2).err().unwrap();
    assert_eq!(e.code, "PLAN_MISMATCH", "{e:?}");
    assert!(stale.quad(l2, 0).is_none());
    // The new plan's requests draw it.
    stale.set_requests(captions::requests(after.drawn(), &plan2));
    assert!(matches!(stale.picture(l2), Ok(Picture::Part(_))));

    // Past the browser's pixel limit (half the look worker's): `MEDIA_LIMIT`, the layer's skip,
    // where the look worker's limit still draws it.
    let caption = l.caption.as_ref().unwrap();
    let m = fin_text::Measurer::new(Arc::new(fetched.clone()));
    let shaped = fin_captions::shaped_text(m.shape(&requests[&l.item]).unwrap()).unwrap();
    let mut refused = false;
    for k in 2..16 {
        let big = Size::new(1080 * k, 1920 * k);
        let scale = captions::raster_scale(plan.resolution, big, l);
        let Ok(r) = fin_captions::raster_with(caption, &shaped, &fetched, scale, captions::mode(l))
        else {
            break;
        };
        if u64::from(r.size.width) * u64::from(r.size.height) <= captions::MAX_RASTER_PIXELS {
            continue;
        }
        let mut src = Captions::default();
        src.set_fonts(fetched.clone());
        src.set_requests(requests.clone());
        src.nest(plan.resolution, big);
        let e = src.picture(l).err().unwrap();
        assert_eq!(
            (
                e.code.as_str(),
                &e.details["limit"],
                &e.details["maxPixels"]
            ),
            (
                "MEDIA_LIMIT",
                &json!("captionRaster"),
                &json!(captions::MAX_RASTER_PIXELS)
            ),
            "{e:?}"
        );
        refused = true;
        break;
    }
    assert!(refused, "an output past the browser's limit is reached");
}

/// A new plan's requests let go of the caption drawn last: its word quads were that plan's.
pub fn requests_forget_the_last_layer() {
    let (project_json, frames, files) = pinned("22-caption-animation");
    let mut fetched = FetchedFonts::new();
    for (sha, b) in &files {
        fetched.insert(sha, b.clone()).unwrap();
    }
    let mut s =
        Session::from_snapshot(&serde_json::to_string(&project_json).unwrap(), 1, None).unwrap();
    s.set_fonts(fetched.clone());
    let mut src = Captions::default();
    src.set_fonts(fetched);
    let mut seen = false;
    for t in &frames {
        let plan = s.frame("tl1", t.parse::<Rational>().unwrap()).unwrap();
        let requests = captions::requests(s.drawn(), &plan);
        src.set_requests(requests.clone());
        src.nest(plan.resolution, Size::new(1080, 1920));
        for l in plan.layers.iter().filter(|l| l.caption.is_some()) {
            assert!(src.picture(l).is_ok());
            if src.quad(l, 0).is_some() {
                src.set_requests(requests.clone());
                assert!(src.quad(l, 0).is_none(), "t={t} {}: forgotten", l.item);
                seen = true;
            }
        }
    }
    assert!(seen, "a frame draws word quads");
}

/// The caption input limits (#860 review, `core/caption_limits.rs`): an oversized payload, request
/// map or single caption is `MEDIA_LIMIT {limit: captionInput}` before it is decoded or shaped.
pub fn input_limits() {
    use fin_wasm::core::caption_limits as limits;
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
    let req = requests[&l.item].clone();
    let what = |e: &CoreError| {
        (
            e.code.clone(),
            e.details["limit"].clone(),
            e.details["what"].clone(),
        )
    };
    let limit = |w: &str| ("MEDIA_LIMIT".to_string(), json!("captionInput"), json!(w));

    // The real requests pass.
    captions::parse_requests(&serde_json::to_string(&requests).unwrap()).unwrap();
    // A payload past its bytes, refused before it is parsed (not JSON at all here).
    let e = captions::parse_requests(&"x".repeat(limits::MAX_REQUESTS_JSON_BYTES + 1)).unwrap_err();
    assert_eq!(what(&e), limit("requestsJson"));
    assert_eq!(
        e.details["max"],
        json!(limits::MAX_REQUESTS_JSON_BYTES as f64)
    );
    // A request map past its count.
    let many: std::collections::BTreeMap<String, _> = (0..=limits::MAX_REQUESTS)
        .map(|i| (format!("cap{i}"), req.clone()))
        .collect();
    let e = captions::parse_requests(&serde_json::to_string(&many).unwrap()).unwrap_err();
    assert_eq!(what(&e), limit("requests"));
    assert_eq!(e.details["value"], json!((limits::MAX_REQUESTS + 1) as f64));
    // One caption past its words, its text or its faces.
    let one = |r: &fin_core::layout::TextRequest| {
        let m: std::collections::BTreeMap<_, _> = [(l.item.clone(), r.clone())].into();
        captions::parse_requests(&serde_json::to_string(&m).unwrap()).unwrap_err()
    };
    let mut words = req.clone();
    words.words = vec!["w".into(); limits::MAX_WORDS + 1];
    let e = one(&words);
    assert_eq!(what(&e), limit("words"));
    assert_eq!(e.details["item"], json!(l.item));
    let mut text = req.clone();
    text.words = vec!["w".repeat(limits::MAX_TEXT_BYTES + 1)];
    assert_eq!(what(&one(&text)), limit("textBytes"));
    let mut faces = req.clone();
    faces.faces = vec![req.faces[0].clone(); limits::MAX_FACES + 1];
    assert_eq!(what(&one(&faces)), limit("faces"));

    // A plan's caption past its words: the layer's skip, before its request is shaped.
    let mut big = l.clone();
    let c = big.caption.as_mut().unwrap();
    let w = c.words[0].clone();
    c.words = vec![w; limits::MAX_WORDS + 1];
    let mut src = Captions::default();
    src.set_fonts(fetched.clone());
    src.set_requests(requests.clone());
    src.nest(plan.resolution, Size::new(1080, 1920));
    let e = src.picture(&big).err().unwrap();
    assert_eq!(
        (e.code.as_str(), &e.details["what"], &e.details["item"]),
        ("MEDIA_LIMIT", &json!("words"), &json!(l.item))
    );
    assert!(src.picture(l).is_ok());
    // `rasterCaption`'s core: the plan and the request checked before shaping.
    let e = captions::raster(
        big.caption.as_ref().unwrap(),
        &req,
        &fetched,
        1.0,
        Scaled::Inline,
    )
    .unwrap_err();
    assert_eq!(what(&e), limit("words"));
    let e = captions::raster(
        l.caption.as_ref().unwrap(),
        &text,
        &fetched,
        1.0,
        Scaled::Inline,
    )
    .unwrap_err();
    assert_eq!(what(&e), limit("textBytes"));
}

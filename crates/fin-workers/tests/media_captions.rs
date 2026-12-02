//! Caption layers in `media.look` (6D Task 20): a pop-animated caption block (preset `bold`,
//! Inter Bold from the warmed font cache `FIN_FONT_CACHE`) over the pattern clip, shaped by the
//! worker's measurer, rasterised by `fin-captions` and drawn by the GPU compositor within T1 of
//! the CPU reference over the same pictures; the reference's frame of the caption alone at the
//! pop's peak is T0 (`fixtures/captions_t0.json`). A caption whose font is not in the cache is
//! the layer's `CAPTIONS_UNMEASURED` skip; a tampered cache entry fails the look with the plan
//! hash's `PLAN_MISMATCH`, and shaped boxes that differ from the plan's (a test hook) with the
//! raster's. Without the font cache the tests print a notice and pass;
//! `FIN_REQUIRE_FONTS=1` makes them fail.
// Tests build fixtures and read outputs by path (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

use crate::media_support;
use crate::support;

use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use fin_captions::{CaptionRaster, Scaled};
use fin_codecs::FrameReader;
use fin_compositor::{
    LayerIssue, PartPicture, Picture, PictureProvider, RectF64, RgbaColour, RgbaPicture,
    SourceFrame, caption_quads, compare,
};
use fin_container::Limits;
use fin_core::eval::{FramePlan, ItemKind, Layer, eval_frame};
use fin_core::{
    CaptionBlock, FontPin, InsertMode, ItemBody, ItemInsert, MemIds, Op, ParamValue, Project,
    Rational, SCHEMA_VERSION, TrackAdd, TrackKind, Tx, Word, apply_tx,
};
use fin_jobs::HostMsg;
use fin_media::jobs::{
    InputName, LookParams, LookResult, ManifestFonts, PlanSample, RenderManifest,
};
use fin_media::{Size, frame_at};
use fin_text::{FontBytes, Measurer};
use media_support::{Fixture, OUT, gpu_or_skip, plan_hash, r, read_png, worker_env};
use serde_json::{Value, json};
use support::{Job, Proc, no_calls, spawn_with};

/// Inter Variable, which the catalog pins for Inter Bold.
const INTER: &str = "4989b125924991b90d05b2d16e0e388c48f7d5bb8b30539bbf9c755278d0ccaf";
const T0: &str = include_str!("fixtures/captions_t0.json");

fn required() -> bool {
    std::env::var("FIN_REQUIRE_FONTS").is_ok_and(|v| v == "1")
}

/// Inter's bytes from the warmed cache, or `None` with a notice.
fn inter() -> Option<Vec<u8>> {
    let Some(dir) = std::env::var_os("FIN_FONT_CACHE").map(PathBuf::from) else {
        assert!(
            !required(),
            "FIN_REQUIRE_FONTS=1: FIN_FONT_CACHE is not set"
        );
        eprintln!("media_captions: skipped, FIN_FONT_CACHE is not set");
        return None;
    };
    let bytes = std::fs::read(dir.join(INTER)).ok();
    assert!(
        bytes.is_some() || !required(),
        "FIN_REQUIRE_FONTS=1: Inter is not in the cache"
    );
    bytes
}

/// Font bytes from a cache directory, by SHA-256 (the file named by it).
struct CacheBytes(PathBuf);

impl FontBytes for CacheBytes {
    fn get(&self, sha256: &str) -> Option<Arc<[u8]>> {
        std::fs::read(self.0.join(sha256)).ok().map(Into::into)
    }
}

/// The pattern fixture with a caption track over it: "one two three" (a word a second from 0)
/// in preset `bold` popping (`animation: pop`), Inter Bold pinned, and a font cache of its own
/// (`fonts`) holding Inter's file, or nothing (`with_font: false`).
struct CaptionFixture {
    fx: Fixture,
    fonts: PathBuf,
    item: String,
}

impl CaptionFixture {
    fn new(inter: Option<&[u8]>) -> CaptionFixture {
        CaptionFixture::with(inter, &[])
    }

    /// [`CaptionFixture::new`] with the block's style `overrides` besides `animation: pop`.
    fn with(inter: Option<&[u8]>, overrides: &[(&str, ParamValue)]) -> CaptionFixture {
        let mut fx = Fixture::new();
        let fonts = fx.dir.path().join("fonts");
        std::fs::create_dir_all(&fonts).unwrap();
        if let Some(bytes) = inter {
            std::fs::write(fonts.join(INTER), bytes).unwrap();
        }
        let pin: FontPin = serde_json::from_value(json!({
            "family": "Inter", "weight": 700, "italic": false, "face": 0,
            "sha256": INTER, "size": 879708, "format": "ttf",
            "scripts": ["Cyrl", "Grek", "Latn"],
            "source": { "type": "catalog", "entry": "inter", "style": "bold", "catalog": "2026.11.1" }
        }))
        .unwrap();
        fx.project.fonts.pins.insert("Inter|700|normal".into(), pin);
        let word = |text: &str, s: i64| Word {
            text: text.into(),
            start: Rational::from_int(s),
            end: Rational::from_int(s + 1),
        };
        let ops: Vec<Op> = vec![
            TrackAdd {
                id: "$tc".into(),
                timeline: "tl1".into(),
                kind: TrackKind::Caption,
                index: None,
                name: None,
            }
            .into(),
            ItemInsert {
                id: "$cap".into(),
                track: "$tc".into(),
                at: Rational::zero(),
                duration: Rational::from_int(2),
                mode: InsertMode::Ripple,
                body: ItemBody::Caption {
                    block: CaptionBlock {
                        words: vec![word("one", 0), word("two", 1)],
                        style: "preset:bold".into(),
                        overrides: overrides
                            .iter()
                            .map(|(k, v)| (k.to_string(), v.clone()))
                            .chain([("animation".to_string(), ParamValue::Text("pop".into()))])
                            .collect::<BTreeMap<_, _>>(),
                        source: None,
                    },
                },
            }
            .into(),
        ];
        let tx = Tx {
            tx_id: "tx-caption".into(),
            author: "test".into(),
            branch: "main".into(),
            base_rev: 0,
            schema_version: SCHEMA_VERSION,
            args_hash: None,
            via: None,
            seen_rev: None,
            stack: None,
            subject: None,
            ops,
        };
        fx.project = apply_tx(&fx.project, &tx, &mut MemIds::after(&fx.project))
            .unwrap()
            .project;
        let item = caption_items(&fx.project).remove(0);
        CaptionFixture { fx, fonts, item }
    }

    /// The plan the host samples at `t`: measured over the fixture's font cache.
    fn plan(&self, t: Rational) -> FramePlan {
        let m = Measurer::new(Arc::new(CacheBytes(self.fonts.clone())));
        eval_frame(&self.fx.project, "tl1", t, Some(&m)).unwrap()
    }

    fn manifest(&self) -> RenderManifest {
        let mut m = self.fx.manifest();
        m.fonts = ManifestFonts {
            cache_input: Some(InputName::fonts()),
            files: Vec::new(),
        };
        self.fx
            .bind(InputName::fonts(), support::bound_dir(&self.fonts));
        m
    }

    fn params(&self, at: &[Rational]) -> LookParams {
        let mut p = self.fx.params(at);
        p.plan_samples = at
            .iter()
            .map(|&t| PlanSample {
                at: t,
                blake3: plan_hash(&self.plan(t)),
            })
            .collect();
        p
    }

    /// The CPU reference at `t` over the same clip frames and captions drawn here.
    fn reference(&self, plan: &FramePlan) -> Vec<u8> {
        let mut src = Reference {
            project: &self.fx.project,
            fonts: CacheBytes(self.fonts.clone()),
            clips: HashMap::from([(self.fx.av1_id.clone(), self.fx.av1.clone())]),
            readers: HashMap::new(),
            frame: plan.resolution,
            raster: None,
            inline: false,
        };
        fin_compositor::reference::render(plan, &mut src, OUT).rgba8
    }
}

fn caption_items(p: &Project) -> Vec<String> {
    p.timelines
        .iter()
        .flat_map(|t| &t.tracks)
        .flat_map(|t| &t.items)
        .filter(|i| matches!(i.body, ItemBody::Caption { .. }))
        .map(|i| i.id.clone())
        .collect()
}

/// The reference's pictures: clips decoded here, captions shaped and drawn here (the output
/// scale `out / frame`, quads for a layer `caption_quads` allows).
struct Reference<'a> {
    project: &'a Project,
    fonts: CacheBytes,
    clips: HashMap<String, PathBuf>,
    readers: HashMap<String, FrameReader<File>>,
    frame: fin_core::Resolution,
    raster: Option<(CaptionRaster, Vec<f64>, f64)>,
    /// Scaled words drawn into the block whatever the layer (`Scaled::Inline`).
    inline: bool,
}

fn part(size: Size, data: &[u8], frame: Size, rect: RectF64) -> Picture<'_> {
    Picture::Part(PartPicture {
        raster: RgbaPicture {
            size,
            data,
            colour: RgbaColour::Rec709Encoded,
            display: frame,
        },
        rect,
    })
}

impl Reference<'_> {
    fn draw_caption(&mut self, l: &Layer) -> (CaptionRaster, Vec<f64>, f64) {
        let plan = l.caption.as_ref().unwrap();
        let item = self
            .project
            .timelines
            .iter()
            .flat_map(|t| &t.tracks)
            .flat_map(|t| &t.items)
            .find(|i| i.id == l.item)
            .unwrap();
        let ItemBody::Caption { block } = &item.body else {
            unreachable!()
        };
        let req =
            fin_core::captions::caption_request(self.project, block, item.duration, self.frame)
                .unwrap();
        let m = Measurer::new(Arc::new(CacheBytes(self.fonts.0.clone())));
        let shaped = fin_captions::shaped_text(m.shape(&req).unwrap()).unwrap();
        let scale = (f64::from(OUT.width) / f64::from(self.frame.width))
            .max(f64::from(OUT.height) / f64::from(self.frame.height));
        let mode = if caption_quads(l) && !self.inline {
            Scaled::Quads
        } else {
            Scaled::Inline
        };
        let r = fin_captions::raster_with(plan, &shaped, &self.fonts, scale, mode).unwrap();
        let scales = plan.words.iter().map(|w| w.scale).collect();
        (r, scales, scale)
    }

    fn frame_size(&self) -> Size {
        Size::new(self.frame.width, self.frame.height)
    }
}

impl PictureProvider for Reference<'_> {
    fn picture(&mut self, l: &Layer) -> Result<Picture<'_>, LayerIssue> {
        if l.kind == ItemKind::Caption {
            let drawn = self.draw_caption(l);
            self.raster = Some(drawn);
            let frame = self.frame_size();
            let (r, _, scale) = self.raster.as_ref().unwrap();
            assert!(r.size.width > 0, "the block draws");
            let rect = RectF64 {
                x: r.origin[0],
                y: r.origin[1],
                width: f64::from(r.size.width) / scale,
                height: f64::from(r.size.height) / scale,
            };
            let size = Size::new(r.size.width, r.size.height);
            return Ok(part(size, &r.rgba8, frame, rect));
        }
        let s = l.source.as_ref().unwrap();
        if !self.readers.contains_key(&s.asset) {
            let reader = FrameReader::open(
                File::open(&self.clips[&s.asset]).unwrap(),
                &Limits::default(),
                &fin_codecs::ProbeResult::software_only(),
            )
            .unwrap();
            self.readers.insert(s.asset.clone(), reader);
        }
        let reader = self.readers.get_mut(&s.asset).unwrap();
        let video = reader.info().video.clone().unwrap();
        let index = frame_at(reader.table(), s.time).index;
        let f = reader.frame(index).unwrap();
        Ok(Picture::Yuv(SourceFrame {
            format: f.format,
            size: f.size,
            planes: [&f.planes[0].data, &f.planes[1].data, &f.planes[2].data],
            strides: [f.planes[0].stride, f.planes[1].stride, f.planes[2].stride],
            colour: video.colour.resolve_defaults(f.size.height),
            hdr: video.hdr,
            rotation: video.rotation,
            pixel_aspect: video.pixel_aspect,
            display: None,
        }))
    }

    fn quad(&mut self, l: &Layer, index: usize) -> Option<Picture<'_>> {
        if l.kind != ItemKind::Caption {
            return None;
        }
        let frame = self.frame_size();
        let (r, scales, _) = self.raster.as_ref()?;
        let q = r.quads.get(index)?;
        let [x, y, width, height] = q.placed(scales[q.word]);
        let size = Size::new(q.size.width, q.size.height);
        Some(part(
            size,
            &q.rgba8,
            frame,
            RectF64 {
                x,
                y,
                width,
                height,
            },
        ))
    }
}

fn warm_worker() -> Proc {
    let mut p = spawn_with(&["media", "--warm"], &worker_env());
    assert!(p.hello().warm);
    p
}

fn look_run(p: &mut Proc, job: &Job, params: &LookParams) -> support::Run {
    let start = job.start(
        "media.look",
        serde_json::to_value(params).unwrap(),
        &["in/snapshot.json", "in/manifest.json", "out/"],
    );
    p.send(&HostMsg::Start(start));
    p.drive(no_calls)
}

/// The pop's peak on word "two": 75 ms after its start.
fn peak() -> Rational {
    r("43/40")
}

/// The reference's frame of the caption alone at the pop's peak: the popping word is a quad at
/// scale 1.15, and the frame's BLAKE3 is pinned (T0: the raster and the reference are
/// cross-architecture; no decoded video in it).
#[test]
fn pop_word_quad_scaled() {
    let Some(font) = inter() else { return };
    let fx = CaptionFixture::new(Some(&font));
    let mut plan = fx.plan(peak());
    plan.layers.retain(|l| l.kind == ItemKind::Caption);
    assert_eq!(plan.layers.len(), 1);
    let caption = plan.layers[0].caption.as_ref().unwrap();
    assert!(caption.layout.is_some(), "measured");
    assert_eq!(caption.words[1].scale, 1.15, "the pop's peak");
    assert_eq!(caption.words[0].scale, 1.0);
    let mut src = Reference {
        project: &fx.fx.project,
        fonts: CacheBytes(fx.fonts.clone()),
        clips: HashMap::new(),
        readers: HashMap::new(),
        frame: plan.resolution,
        raster: None,
        inline: false,
    };
    let out = fin_compositor::reference::render(&plan, &mut src, OUT);
    assert!(out.skipped.is_empty(), "{:?}", out.skipped);
    let (drawn, _, _) = src.raster.as_ref().unwrap();
    assert_eq!(drawn.quads.len(), 1);
    assert_eq!(drawn.quads[0].word, 1);
    let hash = blake3::hash(&out.rgba8).to_hex().to_string();
    let golden: Value = serde_json::from_str(T0).unwrap();
    if std::env::var("FIN_CAPTIONS_BLESS").is_ok_and(|v| v == "1") {
        let mut g = golden;
        g["hashes"]["pop-peak-reference"] = json!(hash);
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/captions_t0.json");
        std::fs::write(path, serde_json::to_string_pretty(&g).unwrap() + "\n").unwrap();
        return;
    }
    assert_eq!(
        golden["hashes"]["pop-peak-reference"].as_str(),
        Some(hash.as_str()),
        "the reference frame at the pop's peak moved (bless with FIN_CAPTIONS_BLESS=1)"
    );
    // The popped word is larger than at rest: more of the frame is drawn at the peak.
    let mut rest = fx.plan(r("1"));
    rest.layers.retain(|l| l.kind == ItemKind::Caption);
    let at_rest = fin_compositor::reference::render(&rest, &mut src, OUT);
    let lit = |v: &[u8]| v.chunks(4).filter(|p| p[..3] != [0, 0, 0]).count();
    assert!(lit(&out.rgba8) > lit(&at_rest.rgba8));
}

/// A pop whose quad would reach its neighbour's ink ("one two" with a 16 px black stroke: the
/// popped word's stroke over "one"'s fill) composites as the block with the word drawn into it
/// would (plan Decision 18's order, every stroke under every fill): the raster draws it inline,
/// with no quad, and the frame is the inline one bit for bit.
#[test]
fn overlapping_pop_composites_as_inline() {
    let Some(font) = inter() else { return };
    let fx = CaptionFixture::with(Some(&font), &[("stroke.width", ParamValue::Number(16.0))]);
    let mut plan = fx.plan(peak());
    plan.layers.retain(|l| l.kind == ItemKind::Caption);
    let caption = plan.layers[0].caption.as_ref().unwrap();
    assert_eq!(caption.words[1].scale, 1.15, "the pop's peak");
    assert_eq!(caption.paint.stroke.as_ref().map(|s| s.width), Some(16.0));
    assert!(caption_quads(&plan.layers[0]));
    let render = |inline: bool| {
        let mut src = Reference {
            project: &fx.fx.project,
            fonts: CacheBytes(fx.fonts.clone()),
            clips: HashMap::new(),
            readers: HashMap::new(),
            frame: plan.resolution,
            raster: None,
            inline,
        };
        let out = fin_compositor::reference::render(&plan, &mut src, OUT);
        assert!(out.skipped.is_empty(), "{:?}", out.skipped);
        let quads = src.raster.as_ref().unwrap().0.quads.len();
        (out.rgba8, quads)
    };
    let (composite, quads) = render(false);
    let (inline, _) = render(true);
    assert_eq!(quads, 0, "the overlapping pop has no quad");
    assert!(composite == inline, "the composite is the inline one");
}

/// A reel frame with a caption: no skip; within T1 of the reference over the same pictures at
/// rest, at the pop's peak and on the second word; the caption changes the frame.
#[test]
fn look_draws_captions() {
    if !gpu_or_skip("look_draws_captions") {
        return;
    }
    let Some(font) = inter() else { return };
    let fx = CaptionFixture::new(Some(&font));
    let times = [r("1/2"), peak(), r("3/2")];
    let job = fx.fx.job(Some(&fx.manifest()));
    let mut p = warm_worker();
    let run = look_run(&mut p, &job, &fx.params(&times));
    let res: LookResult = serde_json::from_value(run.result().clone()).unwrap();
    assert!(res.skipped.is_empty(), "{:?}", res.skipped);
    for (frame, &t) in res.frames.iter().zip(&times) {
        let (size, rgba) = read_png(&job.out().join(&frame.file));
        assert_eq!(size, OUT);
        let reference = fx.reference(&fx.plan(t));
        let t1 = compare::t1(&rgba, &reference);
        assert!(compare::passes(&t1), "T1 at {t}: {t1:?}");
        assert_ne!(rgba, fx.fx.reference(t), "the caption is drawn at {t}");
    }
    // A second look in the warm worker draws the same frames (its cache serves them).
    let job2 = fx.fx.job(Some(&fx.manifest()));
    let run = look_run(&mut p, &job2, &fx.params(&times));
    let again: LookResult = serde_json::from_value(run.result().clone()).unwrap();
    for (a, b) in res.frames.iter().zip(&again.frames) {
        let (_, x) = read_png(&job.out().join(&a.file));
        let (_, y) = read_png(&job2.out().join(&b.file));
        assert_eq!(x, y, "the cached caption draws the same");
    }
}

/// The pinned font is not in the cache: the host's plan and the worker's both leave the
/// caption unmeasured, and the look reports the layer's one skip `CAPTIONS_UNMEASURED {reason:
/// fontMissing, keys, items}` (not drawn) over the clip.
#[test]
fn unmeasured_caption_skipped_with_keys() {
    if !gpu_or_skip("unmeasured_caption_skipped_with_keys") {
        return;
    }
    let fx = CaptionFixture::new(None);
    let times = [r("1/2")];
    let job = fx.fx.job(Some(&fx.manifest()));
    let mut p = warm_worker();
    let run = look_run(&mut p, &job, &fx.params(&times));
    let res: LookResult = serde_json::from_value(run.result().clone()).unwrap();
    assert_eq!(res.skipped.len(), 1, "{:?}", res.skipped);
    let s = &res.skipped[0];
    assert_eq!(
        (s.code.as_str(), s.kind, s.drawn),
        ("CAPTIONS_UNMEASURED", ItemKind::Caption, false)
    );
    assert_eq!(s.details["reason"], "fontMissing");
    assert_eq!(s.details["keys"], json!(["Inter|700|normal"]));
    assert_eq!(s.details["items"], json!([fx.item]));
    let (_, rgba) = read_png(&job.out().join(&res.frames[0].file));
    let t1 = compare::t1(&rgba, &fx.fx.reference(r("1/2")));
    assert!(compare::passes(&t1), "the clip alone: {t1:?}");
}

/// The font cache's entry tampered with after the host planned: the worker's measurer refuses
/// the bytes (their SHA-256 is not their name), so the worker's own plan leaves the caption
/// unmeasured and its hash differs from the host's: the look fails with the plan hash's
/// `PLAN_MISMATCH {reason: hash}` (`look.rs`) before drawing. The raster's own check is
/// `look_caption_raster_mismatch_fails`.
#[test]
fn look_caption_plan_hash_mismatch_fails() {
    if !gpu_or_skip("look_caption_plan_hash_mismatch_fails") {
        return;
    }
    let Some(font) = inter() else { return };
    let fx = CaptionFixture::new(Some(&font));
    let times = [r("1/2")];
    let params = fx.params(&times);
    let mut tampered = font.clone();
    let n = tampered.len();
    tampered[n / 2] ^= 0x5a;
    std::fs::write(fx.fonts.join(INTER), &tampered).unwrap();
    let job = fx.fx.job(Some(&fx.manifest()));
    let mut p = warm_worker();
    let run = look_run(&mut p, &job, &params);
    let e = run.error();
    assert_eq!(e.code, "PLAN_MISMATCH", "{e:?}");
    assert_eq!(e.details["reason"], "hash", "{e:?}");
    assert_eq!(e.details["at"], json!(r("1/2")));
}

/// The plan's hash matches but the worker's shaped word boxes do not make the plan's layout
/// (`FIN_TEST_CAPTION_GLYPHS_SHIFT` nudges them after shaping): the raster's `PLAN_MISMATCH
/// {reason: glyphs, word}` is not a layer skip but the frame's fatal error, and fails the look
/// with the frame's time `at`.
#[test]
fn look_caption_raster_mismatch_fails() {
    if !gpu_or_skip("look_caption_raster_mismatch_fails") {
        return;
    }
    let Some(font) = inter() else { return };
    let fx = CaptionFixture::new(Some(&font));
    let times = [r("1/2"), r("3/2")];
    let job = fx.fx.job(Some(&fx.manifest()));
    let mut env = worker_env();
    env.push(("FIN_TEST_CAPTION_GLYPHS_SHIFT", "1".into()));
    let mut p = spawn_with(&["media", "--warm"], &env);
    assert!(p.hello().warm);
    let run = look_run(&mut p, &job, &fx.params(&times));
    let e = run.error();
    assert_eq!(e.code, "PLAN_MISMATCH", "{e:?}");
    assert_eq!(e.details["reason"], "glyphs", "{e:?}");
    assert_eq!(e.details["word"], 0, "{e:?}");
    assert_eq!(e.details["at"], json!(r("1/2")), "the first frame's time");
}

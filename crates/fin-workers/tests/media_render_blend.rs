//! Frame blending in `media.render` (6D Decision 26 in an export): a clip with
//! `frameBlend: blend` at a retimed speed is exported from the two frames around each source
//! time, as `media.look` draws it, and its pair stays inside the clip's source range at its
//! first and last frames. Every frame of the export, decoded with dav1d, is held at T5 (PSNR
//! ≥ 38 dB, Y, U and V pooled; SSIM ≥ 0.97 on luma) against the CPU reference render of the
//! same plans (`fin_compositor::reference`) fed each blended clip's pair by a test provider over
//! the original (`frame_pair_at` on its own table), placed in the template's frame by the
//! worker's own frame function (`letterbox::frame_nv12`). Each row prints its worst frame
//! (`T5 <row>: …`). GPU tests pick the adapter with `FIN_GPU` and skip without one unless
//! `FIN_REQUIRE_GPU=1`.
//!
//! Readiness audit XCUT-4 (the 6D layers merge into `sources.rs`): a blended export whose
//! original is gone is refused `ORIGINALS_MISSING` even with a verified proxy at hand, and a
//! blended pair past the original's last frame is `SOURCE_OUT_OF_RANGE`, never a silent clamp to
//! a proxy. Both run the real kind (whose manifest never lists a proxy) and the `test-hooks`
//! probe `media.testRenderVideo` with `checkManifest: false`, so the provider's own rule
//! (`SourceMode::reads`) faces a manifest that lists one.
// Tests build fixtures and read outputs by path (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

use crate::media_support;
use crate::support;

use std::fs::File;
use std::path::{Path, PathBuf};

use fin_codecs::fixture::{ClipSpec, pattern_clip};
use fin_codecs::{DecodedFrame, FrameReader};
use fin_compositor::{
    FramePair, LayerIssue, Nv12Frame, Picture, PictureProvider, SourceFrame, letterbox, reference,
};
use fin_container::Limits;
use fin_core::eval::{FramePlan, Layer, eval_audio, eval_frame};
use fin_core::{
    AssetAdd, FrameBlend, InsertMode, ItemBody, ItemInsert, MemIds, Op, Project, Rational,
    Resolution, SCHEMA_VERSION, Tx, VideoInfo, apply_internal, new_project,
};
use fin_jobs::HostMsg;
use fin_media::export::fit::{Viewport, fit_inside, output_size};
use fin_media::export::template::fixture as template_fixture;
use fin_media::jobs::render::ExportReport;
use fin_media::jobs::{
    Bound, InputName, JobSnapshot, MANIFEST_VERSION, ManifestAsset, ManifestFonts, PlanSample,
    RenderManifest, RenderParams, RenderPurpose, RenderRange, RenderResult, audio_plan_hash,
};
use fin_media::quality::{psnr_nv12, ssim_luma};
use fin_media::testing::read_id_y;
use fin_media::{PixelFormat, Size, VideoTrackInfo, frame_at, frame_pair_at};
use media_support::{gpu_or_skip, make_proxy_of, plan_hash, worker_env};
use serde_json::{Value, json};
use support::{Job, Run, binding, bound_file, no_calls, spawn_with, write_manifest};

/// T5's floors (spec §13.2).
const T5_PSNR: f64 = 38.0;
const T5_SSIM: f64 = 0.97;
const SIZE: Size = Size::new(320, 180);
/// The pattern clip: 90 frames at 30 fps (its frame ids are its frame indices).
const CLIP_FRAMES: u32 = 90;
/// The clip's speed: each output frame advances 0.4 source frames, so the pair's weight
/// cycles through 0, 0.4, 0.8, 0.2, 0.6 (from a whole source frame).
const SPEED: (i64, i64) = (2, 5);

fn q(n: i64, d: i64) -> Rational {
    Rational::new(n, d).unwrap()
}

/// A one-clip project on `tl1` (320 × 180 at 30 fps): the pattern clip from `source_in` over
/// `[0, duration)` at [`SPEED`], blended when `blend`.
struct Fixture {
    _dir: tempfile::TempDir,
    path: PathBuf,
    asset: String,
    project: Project,
    duration: Rational,
    /// The clip's binding as the host made it at `prepare` (before a test deletes the file).
    bound: Bound,
    /// The proxy entries a test listed, bound.
    proxies: std::cell::RefCell<Vec<(InputName, Bound)>>,
}

fn fixture(source_in: Rational, duration: Rational, blend: bool) -> Fixture {
    fixture_of(source_in, duration, blend, q(i64::from(CLIP_FRAMES), 30))
}

/// [`fixture`] with the asset's duration as the model records it (`asset_duration`): longer
/// than the file's 90 frames lets a clip's source time run past the original's last frame.
fn fixture_of(
    source_in: Rational,
    duration: Rational,
    blend: bool,
    asset_duration: Rational,
) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let path = root.join("pattern.mp4");
    let spec = ClipSpec {
        frames: CLIP_FRAMES,
        size: SIZE,
        keyint: 30,
        ..ClipSpec::default()
    };
    std::fs::write(&path, pattern_clip(&spec).unwrap()).unwrap();
    let ops: Vec<Op> = vec![
        AssetAdd::media(
            "$v",
            fin_core::AssetLocation::legacy(path.to_str().unwrap()),
            asset_duration,
            Some(VideoInfo {
                width: SIZE.width,
                height: SIZE.height,
                rate: Rational::from_int(30),
                display: None,
                rotation: None,
                pixel_aspect: None,
            }),
            None,
            "fp-av1",
        )
        .into(),
        ItemInsert {
            id: "$c".into(),
            track: "t1".into(),
            at: Rational::zero(),
            duration,
            mode: InsertMode::Overwrite,
            body: ItemBody::Clip {
                asset: "$v".into(),
                source_in,
                speed: q(SPEED.0, SPEED.1),
            },
        }
        .into(),
    ];
    let mut p = new_project("p1".into(), "Blend".into(), Rational::from_int(30)).unwrap();
    p.timelines[0].resolution = Resolution {
        width: SIZE.width,
        height: SIZE.height,
    };
    let tx = Tx {
        tx_id: "tx-fixture".into(),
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
    let mut project = apply_internal(&p, &tx, &mut MemIds::after(&p))
        .unwrap()
        .project;
    if blend {
        for item in project.timelines[0]
            .tracks
            .iter_mut()
            .flat_map(|t| &mut t.items)
        {
            item.common.frame_blend = FrameBlend::Blend;
        }
    }
    let asset = project.assets.values().next().unwrap().id.clone();
    let fx = Fixture {
        _dir: dir,
        bound: bound_file(&path),
        proxies: Default::default(),
        path,
        asset,
        project,
        duration,
    };
    let want = if blend {
        FrameBlend::Blend
    } else {
        FrameBlend::None
    };
    assert_eq!(fx.plan(Rational::zero()).layers[0].frame_blend, want);
    fx
}

impl Fixture {
    fn plan(&self, t: Rational) -> FramePlan {
        eval_frame(&self.project, "tl1", t, None).unwrap()
    }

    fn range(&self) -> RenderRange {
        RenderRange::of(
            Rational::zero(),
            self.duration,
            Rational::from_int(30),
            self.duration,
        )
        .unwrap()
    }

    fn manifest(&self) -> RenderManifest {
        RenderManifest {
            version: MANIFEST_VERSION,
            assets: vec![ManifestAsset {
                asset: self.asset.clone(),
                kind: fin_core::AssetKind::Media,
                fingerprint: "fp-av1".into(),
                input: InputName::asset(&self.asset).unwrap(),
                proxies: Vec::new(),
            }],
            fonts: ManifestFonts::default(),
            pcm: Default::default(),
        }
    }

    /// The whole timeline with `av1-web` (no audio track: the template's silence), with the
    /// plan samples and the audio plan the host's `prepare` computes.
    fn params(&self) -> RenderParams {
        let range = self.range();
        RenderParams {
            project_id: "p1".into(),
            branch: "main".into(),
            rev: 1,
            facts_digest: "0".repeat(64),
            timeline: "tl1".into(),
            from: Rational::zero(),
            to: self.duration,
            template: template_fixture("av1-web").unwrap().clone(),
            pack: None,
            purpose: RenderPurpose::Export,
            out_name: "export.mp4".into(),
            out: None,
            overwrite: false,
            resolution: None,
            rate: None,
            confine: None,
            plan_samples: (range.sample_frames().into_iter())
                .map(|n| {
                    let at = range.frame_time(n).unwrap();
                    PlanSample {
                        at,
                        blake3: plan_hash(&self.plan(at)),
                    }
                })
                .collect(),
            qualified: vec![],
            software: None,
            audio_plan: Some(audio_plan_hash(
                &eval_audio(&self.project, "tl1", Rational::zero(), self.duration).unwrap(),
            )),
        }
    }

    fn viewport(&self, params: &RenderParams) -> Viewport {
        fit_inside(SIZE, output_size(&params.template, SIZE).unwrap())
    }

    /// Exports the whole timeline on a fresh worker: the job (its `out/export.mp4`) and the
    /// report.
    fn render(&self, params: &RenderParams) -> (Job, ExportReport) {
        let (job, run) = self.run(&self.manifest(), "media.render", params, true);
        let r: RenderResult = serde_json::from_value(run.result().clone()).unwrap();
        (job, r.report)
    }

    /// Runs `kind` (`media.render`, or the probe `media.testRenderVideo` with `checkManifest`)
    /// over `manifest` on a fresh worker.
    fn run(
        &self,
        manifest: &RenderManifest,
        kind: &str,
        params: &RenderParams,
        check_manifest: bool,
    ) -> (Job, Run) {
        let job = Job::new();
        let snapshot = JobSnapshot {
            branch: "main".into(),
            rev: 1,
            project: self.project.clone(),
        };
        let write = |rel: &str, v: Vec<u8>| std::fs::write(job.path(rel), v).unwrap();
        write("in/snapshot.json", serde_json::to_vec(&snapshot).unwrap());
        write_manifest(&job, manifest, &self.binding());
        let mut p = spawn_with(&["media"], &worker_env());
        p.hello();
        let job_params = match kind {
            "media.render" => serde_json::to_value(params).unwrap(),
            _ => json!({ "render": params, "checkManifest": check_manifest }),
        };
        let start = job.start(
            kind,
            job_params,
            &["in/snapshot.json", "in/manifest.json", "out/"],
        );
        p.send(&HostMsg::Start(start));
        let run = p.drive(no_calls);
        (job, run)
    }

    /// The clip's original as the host bound it, and every cache entry of `proxies` (the
    /// directories [`make_proxy_of`] filed).
    fn binding(&self) -> fin_media::jobs::InputBinding {
        let mut b = binding([(InputName::asset(&self.asset).unwrap(), self.bound.clone())]);
        b.inputs.extend(self.proxies.borrow().iter().cloned());
        b
    }

    /// The clip's item id.
    fn item(&self) -> String {
        self.project.timelines[0].tracks[0].items[0].id.clone()
    }

    /// The reference export frame of output frame `n`: the plan at `from + n / rate` drawn by
    /// the CPU reference from `src`, placed in the template's frame.
    fn reference(&self, src: &mut Pairs, vp: &Viewport, n: u64) -> Nv12Frame {
        let t = self.range().frame_time(n).unwrap();
        let out = reference::render(&self.plan(t), src, vp.picture());
        assert!(out.skipped.is_empty(), "{:?}", out.skipped);
        letterbox::frame_nv12(&out.rgba8, vp.picture(), vp)
    }
}

/// The CPU reference's source frames from the original's own `FrameReader`: a blended clip's
/// pair (`frame_pair_at` on its table, inside the layer's source range unless `unbounded`),
/// else the nearest frame (`frame_at`). Both frames of a pair are copied out of the reader.
struct Pairs {
    reader: FrameReader<File>,
    held: [Option<DecodedFrame>; 2],
    /// Ignore the clip's source range: the pair a provider without the clamp would draw.
    unbounded: bool,
}

impl Pairs {
    fn new(fx: &Fixture) -> Pairs {
        let reader = FrameReader::open(
            File::open(&fx.path).unwrap(),
            &Limits::default(),
            &fin_codecs::ProbeResult::software_only(),
        )
        .unwrap();
        Pairs {
            reader,
            held: [None, None],
            unbounded: false,
        }
    }
}

/// `f` as the stream `video` describes it.
fn source<'f>(f: &'f DecodedFrame, video: &VideoTrackInfo) -> Picture<'f> {
    Picture::Yuv(SourceFrame {
        format: f.format,
        size: f.size,
        planes: [&f.planes[0].data, &f.planes[1].data, &f.planes[2].data],
        strides: [f.planes[0].stride, f.planes[1].stride, f.planes[2].stride],
        colour: video.colour.resolve_defaults(f.size.height),
        hdr: video.hdr,
        rotation: video.rotation,
        pixel_aspect: video.pixel_aspect,
        display: None,
    })
}

impl PictureProvider for Pairs {
    fn picture(&mut self, l: &Layer) -> Result<Picture<'_>, LayerIssue> {
        let s = l.source.as_ref().unwrap();
        let i = frame_at(self.reader.table(), s.time).index;
        let video = self.reader.info().video.clone().unwrap();
        let f = self.reader.frame(i).unwrap();
        Ok(source(f, &video))
    }

    fn frame_pair(&mut self, l: &Layer) -> Result<FramePair<'_>, LayerIssue> {
        let s = l.source.as_ref().unwrap();
        let range = if self.unbounded { None } else { s.range() };
        let p = frame_pair_at(self.reader.table(), s.time, range);
        let video = self.reader.info().video.clone().unwrap();
        for (slot, i) in self.held.iter_mut().zip([p.a, p.b]) {
            *slot = Some(self.reader.frame(i).unwrap().clone());
        }
        let [Some(a), Some(b)] = &self.held else {
            unreachable!("both decoded above")
        };
        Ok(FramePair {
            a: source(a, &video),
            b: source(b, &video),
            w: p.weight(),
        })
    }
}

/// A decoded 8-bit 4:2:0 picture as tight NV12 planes.
fn nv12_of(f: &DecodedFrame) -> Nv12Frame {
    let (w, h) = (f.size.width as usize, f.size.height as usize);
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    let rows = |p: &fin_codecs::Plane, width: usize, height: usize| -> Vec<u8> {
        (0..height)
            .flat_map(|r| p.data[r * p.stride..r * p.stride + width].to_vec())
            .collect()
    };
    let y = rows(&f.planes[0], w, h);
    let uv = match f.format {
        PixelFormat::I420 => {
            let (u, v) = (rows(&f.planes[1], cw, ch), rows(&f.planes[2], cw, ch));
            u.iter().zip(&v).flat_map(|(u, v)| [*u, *v]).collect()
        }
        PixelFormat::Nv12 => rows(&f.planes[1], 2 * cw, ch),
        other => panic!("a decoded {other:?} picture is not 8-bit 4:2:0"),
    };
    Nv12Frame {
        size: f.size,
        y,
        uv,
    }
}

/// Every video frame of the export at `path`, decoded in presentation order.
fn decoded(path: &Path) -> Vec<Nv12Frame> {
    let mut r = FrameReader::open(
        File::open(path).unwrap(),
        &Limits::default(),
        &fin_codecs::ProbeResult::software_only(),
    )
    .unwrap();
    (0..r.table().len())
        .map(|i| nv12_of(r.frame(i).unwrap()))
        .collect()
}

/// No warning about the picture (`SOURCE_OUT_OF_RANGE`, `EXPORT_QUALITY_LOW`, …): the
/// silent mix's `LOUDNESS_TARGET_UNREACHABLE` is the only one.
fn picture_warnings_none(report: &ExportReport) {
    let others: Vec<_> = (report.warnings.iter())
        .filter(|w| w.code != "LOUDNESS_TARGET_UNREACHABLE")
        .collect();
    assert!(others.is_empty(), "{others:?}");
}

/// A Y plane as grey RGBA: the luma weights sum to 1, so `ssim_luma` sees Y itself.
fn grey(y: &[u8]) -> Vec<u8> {
    y.iter().flat_map(|v| [*v, *v, *v, 255]).collect()
}

/// PSNR and SSIM of `got` against `want`.
fn measure(got: &Nv12Frame, want: &Nv12Frame) -> (f64, f64) {
    assert_eq!(got.size, want.size);
    let psnr = psnr_nv12(got.size, &got.y, &got.uv, &want.y, &want.uv);
    let ssim = ssim_luma(&grey(&got.y), &grey(&want.y), got.size.width);
    (psnr, ssim)
}

/// The weight of the pair the clip's layer blends at output frame `n` (inside its range).
fn weight(fx: &Fixture, src: &Pairs, n: u64) -> f32 {
    let plan = fx.plan(fx.range().frame_time(n).unwrap());
    let s = plan.layers[0].source.as_ref().unwrap();
    frame_pair_at(src.reader.table(), s.time, s.range()).weight()
}

/// A blended clip at 2/5 speed over 2 s (60 output frames, source frames 0–24): every exported
/// frame within T5 of the blended reference. The row is a real blend: on every frame whose
/// pair mixes 0.4–0.6, the blended reference is measurably below T5 against the unblended
/// one, so an export that drew the nearest frame alone fails here.
#[test]
fn export_blends_like_the_reference() {
    if !gpu_or_skip("export_blends_like_the_reference") {
        return;
    }
    let fx = fixture(Rational::zero(), Rational::from_int(2), true);
    let plain = fixture(Rational::zero(), Rational::from_int(2), false);
    let params = fx.params();
    let (job, report) = fx.render(&params);
    picture_warnings_none(&report);
    let vp = fx.viewport(&params);
    let got = decoded(&job.out().join("export.mp4"));
    assert_eq!(got.len() as u64, fx.range().frames, "N frames decoded");
    let mut blended = Pairs::new(&fx);
    let mut nearest = Pairs::new(&plain);
    let (mut worst_psnr, mut worst_ssim) = ((f64::INFINITY, 0), (f64::INFINITY, 0));
    let mut mixed = 0;
    for (n, got) in got.iter().enumerate() {
        let want = fx.reference(&mut blended, &vp, n as u64);
        let (psnr, ssim) = measure(got, &want);
        let w = weight(&fx, &blended, n as u64);
        if (0.4..=0.6).contains(&w) {
            mixed += 1;
            let unblended = plain.reference(&mut nearest, &vp, n as u64);
            let (apart, _) = measure(&unblended, &want);
            assert!(
                apart < T5_PSNR,
                "frame {n} (w {w}): the blend shows ({apart:.2} dB)"
            );
            let (old, _) = measure(got, &unblended);
            eprintln!("frame {n} (w {w}): {psnr:.2} dB to the blend, {old:.2} dB to nearest");
        }
        assert!(
            psnr >= T5_PSNR && ssim >= T5_SSIM,
            "frame {n} (w {w}): PSNR {psnr:.2} dB, SSIM {ssim:.4} (T5: {T5_PSNR} dB, {T5_SSIM})"
        );
        if psnr < worst_psnr.0 {
            worst_psnr = (psnr, n);
        }
        if ssim < worst_ssim.0 {
            worst_ssim = (ssim, n);
        }
    }
    assert!(mixed >= 20, "{mixed} frames mix 0.4–0.6");
    eprintln!(
        "T5 blend: {} frames, worst PSNR {:.2} dB (frame {}), worst SSIM {:.4} (frame {})",
        got.len(),
        worst_psnr.0,
        worst_psnr.1,
        worst_ssim.0,
        worst_ssim.1
    );
}

/// The clip starts halfway between source frames 10 and 11 (`sourceIn` 7/20 s) and runs 26
/// output frames at 2/5 speed, so its out point (source frame 20.9) falls between frames 20 and
/// 21, and the last output frame's source time (frame 20.5) between them too. Unclamped, the
/// first frame would mix frame 10 (before `in`) and the last frame 21 (past `out`) at half
/// weight; inside the range each draws the frame inside alone: frame 11 first and frame 20
/// last, read from the decoded export's ids, each within T5 of the clamped reference and below
/// it against the unclamped one.
#[test]
fn export_never_blends_past_the_clip_edges() {
    if !gpu_or_skip("export_never_blends_past_the_clip_edges") {
        return;
    }
    let fx = fixture(q(7, 20), q(26, 30), true);
    let params = fx.params();
    let (job, report) = fx.render(&params);
    picture_warnings_none(&report);
    let vp = fx.viewport(&params);
    assert!(!vp.has_bars());
    let got = decoded(&job.out().join("export.mp4"));
    assert_eq!(got.len(), 26);
    let mut clamped = Pairs::new(&fx);
    let mut unbounded = Pairs {
        unbounded: true,
        ..Pairs::new(&fx)
    };
    for (n, id) in [(0usize, 11), (25, 20)] {
        let s = fx.plan(fx.range().frame_time(n as u64).unwrap()).layers[0]
            .source
            .clone()
            .unwrap();
        let open = frame_pair_at(clamped.reader.table(), s.time, None);
        assert_eq!(open.weight(), 0.5, "frame {n}: unclamped, a half mix");
        let (psnr, ssim) = measure(&got[n], &fx.reference(&mut clamped, &vp, n as u64));
        let (apart, _) = measure(&got[n], &fx.reference(&mut unbounded, &vp, n as u64));
        eprintln!(
            "edge frame {n}: PSNR {psnr:.2} dB, SSIM {ssim:.4}; {apart:.2} dB to the unclamped pair"
        );
        assert!(
            psnr >= T5_PSNR && ssim >= T5_SSIM,
            "frame {n}: PSNR {psnr:.2} dB, SSIM {ssim:.4}"
        );
        assert!(
            apart < T5_PSNR,
            "frame {n}: not the unclamped mix ({apart:.2} dB)"
        );
        assert_eq!(
            read_id_y(&got[n].y, SIZE.width, SIZE.height),
            Some(id),
            "frame {n}"
        );
    }
}

/// The probe's kind (`test-hooks`): the export's frames without the encode.
const PROBE: &str = "media.testRenderVideo";

/// Nothing in the job's `out/`.
fn out_is_empty(job: &Job) -> bool {
    std::fs::read_dir(job.out()).unwrap().next().is_none()
}

/// XCUT-4: a blended clip at 2/5 speed whose original is gone, with a verified `1080` proxy of
/// it in the cache. A look draws the blend from the proxy (the control: the proxy stands in);
/// the export is refused `ORIGINALS_MISSING {reason: notFound}` with nothing in `out/`, from the
/// real kind (its manifest lists no proxy, as `prepareRenderJob` writes it) and from the
/// export's provider under a manifest that lists the proxy (`checkManifest: false`): neither
/// the pair nor any other frame is read from the proxy.
#[test]
fn export_blend_refuses_proxy_for_missing_original() {
    if !gpu_or_skip("export_blend_refuses_proxy_for_missing_original") {
        return;
    }
    let fx = fixture(Rational::zero(), Rational::from_int(1), true);
    let params = fx.params();
    // Both manifests describe the original as it was (the host's view at `prepare`).
    let host = fx.manifest();
    let proxy = make_proxy_of(&host.assets[0], &fx.path);
    fx.proxies.borrow_mut().push(proxy.bound());
    let mut listed = host.clone();
    listed.assets[0].proxies = vec![proxy.listed()];
    std::fs::remove_file(&fx.path).unwrap();

    // The control: a look at a mixed frame (source frame 0.4) draws from the proxy, the
    // original offline.
    let at = q(1, 30);
    let look = fin_media::jobs::LookParams {
        timeline: "tl1".into(),
        at: vec![at],
        size: Some(SIZE),
        plan_samples: vec![PlanSample {
            at,
            blake3: plan_hash(&fx.plan(at)),
        }],
        out_name: "look".into(),
        project_id: None,
        branch: None,
        rev: None,
        out_dir: None,
        originals: false,
    };
    let job = Job::new();
    let snapshot = JobSnapshot {
        branch: "main".into(),
        rev: 1,
        project: fx.project.clone(),
    };
    std::fs::write(
        job.path("in/snapshot.json"),
        serde_json::to_vec(&snapshot).unwrap(),
    )
    .unwrap();
    write_manifest(&job, &listed, &fx.binding());
    let mut w = spawn_with(&["media"], &worker_env());
    w.hello();
    w.send(&HostMsg::Start(job.start(
        "media.look",
        serde_json::to_value(&look).unwrap(),
        &["in/snapshot.json", "in/manifest.json", "out/"],
    )));
    let res: fin_media::jobs::LookResult =
        serde_json::from_value(w.drive(no_calls).result().clone()).unwrap();
    assert_eq!(
        res.frames[0].source,
        fin_media::jobs::LookSource::Proxy,
        "the control: a look's proxy stands in for the missing original"
    );

    // The real kind, and the export's provider under a manifest that lists the proxy.
    for (kind, manifest, check) in [
        ("media.render", host.clone(), true),
        (PROBE, listed.clone(), false),
    ] {
        let (job, run) = fx.run(&manifest, kind, &params, check);
        let e = run.error().clone();
        assert_eq!(e.code, "ORIGINALS_MISSING", "{kind}: {e:?}");
        assert_eq!(
            e.details["assets"],
            json!([{ "asset": fx.asset, "reason": "notFound" }]),
            "{kind}: {e:?}"
        );
        assert_eq!(e.details["frame"], 0, "{kind}: refused at the first frame");
        assert!(out_is_empty(&job), "{kind}: nothing in out/");
    }
}

/// XCUT-4: a blended clip whose source runs past the original's last frame (the model records
/// the asset at 6 s, the file holds 3 s; the clip reads from 2.5 s at 2/5 speed for 2 s, so its
/// source times pass frame 89 from output frame 38). The export reports
/// `SOURCE_OUT_OF_RANGE {item}` and draws from the original; the export's provider does the same
/// with a verified proxy listed (`checkManifest: false`): no proxy frame, so no silent clamp.
#[test]
fn export_blend_past_the_original_is_out_of_range() {
    if !gpu_or_skip("export_blend_past_the_original_is_out_of_range") {
        return;
    }
    let fx = fixture_of(q(5, 2), Rational::from_int(2), true, Rational::from_int(6));
    let params = fx.params();
    let item = fx.item();
    let out_of_range = |warnings: &[Value]| -> Vec<Value> {
        warnings
            .iter()
            .filter(|w| w["code"] == "SOURCE_OUT_OF_RANGE")
            .cloned()
            .collect()
    };
    let (_job, report) = fx.render(&params);
    let warnings: Vec<Value> = (report.warnings.iter())
        .map(|w| serde_json::to_value(w).unwrap())
        .collect();
    let found = out_of_range(&warnings);
    assert_eq!(found.len(), 1, "once per item: {warnings:?}");
    assert_eq!(found[0]["details"]["item"], json!(item), "{found:?}");
    assert_eq!(report.frames, 60);

    let proxy = make_proxy_of(&fx.manifest().assets[0], &fx.path);
    fx.proxies.borrow_mut().push(proxy.bound());
    let mut listed = fx.manifest();
    listed.assets[0].proxies = vec![proxy.listed()];
    let (_job, run) = fx.run(&listed, PROBE, &params, false);
    let v = run.result();
    assert_eq!(
        (v["proxied"].as_u64(), v["fallbacks"].as_u64()),
        (Some(0), Some(0)),
        "never a proxy: {v}"
    );
    let found = out_of_range(v["warnings"].as_array().unwrap());
    assert_eq!(found.len(), 1, "{v}");
    assert_eq!(found[0]["details"]["item"], json!(item), "{found:?}");
}

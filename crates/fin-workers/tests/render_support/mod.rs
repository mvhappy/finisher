//! Shared by the T5 and A1 export suites (`media_render_t5.rs`, `media_render_a1.rs`; 6E plan
//! Task 17): a project built with `fin-core` ops, its render job directory and params (plan
//! samples and the audio plan as the host's `prepare` computes them), one `media.render` run
//! in a real `fin-workers media` process, and readers of the exported file (every video frame
//! as NV12, the whole audio track) and of the mix the worker handed its audio encoder (pass 2,
//! rebuilt here and checked against the report's `mixDigest`).
// Tests build fixtures and read outputs by path (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Cursor;
use std::path::Path;

use crate::media_support::{plan_hash, worker_env};
use crate::support::{Job, Run, bound_file, no_calls, spawn_with, write_manifest};
use fin_audio::channels::Canonical;
use fin_audio::loudness::{Limiter, Meter};
use fin_audio::testing::source::MemSource;
use fin_audio::{GainDecision, Mixer, PcmSource, Stereo};
use fin_codecs::fixture::{ClipSpec, encode_all, fixture_config, timing};
use fin_codecs::{FrameReader, RawFrame};
use fin_compositor::Nv12Frame;
use fin_container::{Limits, Mp4Options, Mp4Writer, VideoTrackConfig};
use fin_core::eval::{eval_audio, eval_frame};
use fin_core::{
    AssetAdd, AudioInfo, InsertMode, ItemBody, ItemInsert, MemIds, Op, Project, Rational,
    Resolution, Rotation, SCHEMA_VERSION, Tx, VideoInfo, apply_internal, new_project,
};
use fin_jobs::HostMsg;
use fin_media::backend::EncodePurpose;
use fin_media::export::template::find;
use fin_media::jobs::render::{ExportReport, audio_sample_at};
use fin_media::jobs::{
    InputBinding, InputName, JobSnapshot, MANIFEST_VERSION, ManifestAsset, ManifestFonts,
    PlanSample, RenderManifest, RenderParams, RenderPurpose, RenderRange, RenderResult,
    audio_plan_hash,
};
use fin_media::testing::Yuv420;
use fin_media::{PixelFormat, Size, VideoCodec};

pub const KIND: &str = "media.render";
const FILES: [&str; 3] = ["in/snapshot.json", "in/manifest.json", "out/"];

/// Whether the long rows run (`FIN_LONG_TESTS=1`; Task 22 runs them on the validation hosts).
pub fn long_tests() -> bool {
    std::env::var("FIN_LONG_TESTS").as_deref() == Ok("1")
}

/// `"n"` or `"n/d"`, reduced.
pub fn q(s: &str) -> Rational {
    let (n, d) = s.split_once('/').unwrap_or((s, "1"));
    Rational::new(n.parse().unwrap(), d.parse().unwrap()).unwrap()
}

/// A media asset the project adds: its op handle (`$v`), file, duration and stream facts.
pub struct Media<'a> {
    pub handle: &'a str,
    pub path: &'a Path,
    pub duration: Rational,
    /// `(size, rate, rotation)` of the video stream.
    pub video: Option<(Size, Rational, Option<Rotation>)>,
    pub audio: bool,
}

impl Media<'_> {
    pub fn op(&self) -> Op {
        let video = self.video.map(|(size, rate, rotation)| VideoInfo {
            width: size.width,
            height: size.height,
            rate,
            display: None,
            rotation,
            pixel_aspect: None,
        });
        let audio = self.audio.then_some(AudioInfo {
            sample_rate: 48_000,
            channels: 2,
        });
        let fp = format!("fp-{}", self.handle.trim_start_matches('$'));
        AssetAdd::media(
            self.handle,
            fin_core::AssetLocation::legacy(self.path.to_str().unwrap()),
            self.duration,
            video,
            audio,
            &fp,
        )
        .into()
    }
}

/// A clip of `asset` on `track` over `[at, at + duration)` from `source_in`.
pub fn clip(
    id: &str,
    track: &str,
    at: Rational,
    duration: Rational,
    asset: &str,
    source_in: Rational,
) -> Op {
    ItemInsert {
        id: id.into(),
        track: track.into(),
        at,
        duration,
        mode: InsertMode::Overwrite,
        body: ItemBody::Clip {
            asset: asset.into(),
            source_in,
            speed: Rational::from_int(1),
        },
    }
    .into()
}

/// A project `p1` whose timeline `tl1` runs at `rate` with `size`, after `ops`.
pub fn project(rate: Rational, size: Size, ops: Vec<Op>) -> Project {
    let mut p = new_project("p1".into(), "Export".into(), rate).unwrap();
    p.timelines[0].resolution = Resolution {
        width: size.width,
        height: size.height,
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
    apply_internal(&p, &tx, &mut MemIds::after(&p))
        .unwrap()
        .project
}

/// The id the ops gave the asset at `path`.
pub fn asset_id(p: &Project, path: &Path) -> String {
    let a = p
        .assets
        .values()
        .find(|a| a.location.path == path.to_str().unwrap());
    a.unwrap().id.clone()
}

/// The render manifest over every asset of `p`, each read from its original and no proxy.
pub fn manifest(p: &Project) -> RenderManifest {
    let assets = p
        .assets
        .values()
        .map(|a| ManifestAsset {
            asset: a.id.clone(),
            kind: fin_core::AssetKind::Media,
            fingerprint: a.fingerprint.clone(),
            input: InputName::asset(&a.id).unwrap(),
            proxies: Vec::new(),
        })
        .collect();
    RenderManifest {
        version: MANIFEST_VERSION,
        assets,
        fonts: ManifestFonts::default(),
        pcm: Default::default(),
    }
}

/// Every asset of `p` bound to the file its (legacy, absolute) location names.
pub fn binding(p: &Project) -> InputBinding {
    let mut b = InputBinding::new();
    for a in p.assets.values() {
        b.inputs.insert(
            InputName::asset(&a.id).unwrap(),
            bound_file(Path::new(&a.location.path)),
        );
    }
    b
}

/// The timeline's rate and end.
fn rate_and_end(p: &Project) -> (Rational, Rational) {
    let tl = &p.timelines[0];
    (tl.rate, fin_core::view::timeline_end(tl).unwrap())
}

/// The range `[from, to)` of `p`'s timeline.
pub fn range(p: &Project, from: Rational, to: Rational) -> RenderRange {
    let (rate, end) = rate_and_end(p);
    RenderRange::of(from, to, rate, end).unwrap()
}

/// `[from, to)` with `template`, the plan samples and the audio plan the host's `prepare`
/// computes.
pub fn params(p: &Project, template: &str, from: Rational, to: Rational) -> RenderParams {
    let range = range(p, from, to);
    RenderParams {
        project_id: "p1".into(),
        branch: "main".into(),
        rev: 1,
        facts_digest: "0".repeat(64),
        timeline: "tl1".into(),
        from,
        to,
        template: find(template).unwrap().clone(),
        pack: None,
        purpose: RenderPurpose::Export,
        out_name: "export.mp4".into(),
        out: None,
        overwrite: false,
        resolution: None,
        rate: None,
        confine: None,
        plan_samples: range
            .sample_frames()
            .into_iter()
            .map(|n| {
                let at = range.frame_time(n).unwrap();
                PlanSample {
                    at,
                    blake3: plan_hash(&eval_frame(p, "tl1", at, None).unwrap()),
                }
            })
            .collect(),
        qualified: vec![],
        software: None,
        audio_plan: Some(audio_plan_hash(&eval_audio(p, "tl1", from, to).unwrap())),
    }
}

/// A job directory holding `p` at rev 1 and its manifest.
pub fn job(p: &Project) -> Job {
    let job = Job::new();
    let snapshot = JobSnapshot {
        branch: "main".into(),
        rev: 1,
        project: p.clone(),
    };
    let write = |name: &str, v: Vec<u8>| std::fs::write(job.path(name), v).unwrap();
    write("in/snapshot.json", serde_json::to_vec(&snapshot).unwrap());
    write_manifest(&job, &manifest(p), &binding(p));
    job
}

/// Runs `media.render` once on a fresh worker.
pub fn run(job: &Job, params: &RenderParams) -> Run {
    let mut w = spawn_with(&["media"], &worker_env());
    w.hello();
    let start = job.start(KIND, serde_json::to_value(params).unwrap(), &FILES);
    w.send(&HostMsg::Start(start));
    w.drive(no_calls)
}

/// Renders `params` over `p` and answers the job directory and the export report.
pub fn render(p: &Project, params: &RenderParams) -> (Job, ExportReport) {
    let job = job(p);
    let r: RenderResult = serde_json::from_value(run(&job, params).result().clone()).unwrap();
    (job, r.report)
}

/// A decoded 8-bit 4:2:0 picture as tight NV12 planes (the worker's `nv12_of`).
fn nv12_of(f: &fin_codecs::DecodedFrame) -> Nv12Frame {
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

/// Every video frame of the export at `path`, decoded in presentation order (dav1d, the
/// software decoders; an H.264 export, which no software decoder of ours reads, by this
/// machine's platform decoders: 6E Tasks 20–21), handed to `each` with its index; answers the
/// frame count.
pub fn each_frame(path: &Path, mut each: impl FnMut(usize, &Nv12Frame)) -> usize {
    let open = |caps: &fin_codecs::ProbeResult| {
        FrameReader::open(File::open(path).unwrap(), &Limits::default(), caps)
    };
    let mut r = match open(&fin_codecs::ProbeResult::software_only()) {
        Err(e) if e.code == "CODEC_UNAVAILABLE" => open(&fin_codecs::probe::backends()),
        other => other,
    }
    .unwrap();
    let n = r.table().len();
    for i in 0..n {
        each(i, &nv12_of(r.frame(i).unwrap()));
    }
    n
}

/// The export's whole audio track, decoded (priming and padding cut by the edit list).
pub fn decoded_audio(path: &Path) -> Stereo {
    let mut rd = fin_codecs::audio::AudioReader::open(
        File::open(path).unwrap(),
        &fin_codecs::audio::AudioLimits::default(),
    )
    .unwrap();
    let mut st = Stereo::default();
    while let Some(d) = rd.next().unwrap() {
        for c in d.interleaved.chunks(2) {
            st.l.push(c[0]);
            st.r.push(c[1]);
        }
    }
    st
}

/// Integrated loudness (LUFS) of `x`.
pub fn integrated(x: &Stereo) -> f64 {
    let mut m = Meter::new(2);
    m.push(x);
    m.measured().integrated.unwrap()
}

/// The mix the worker handed its audio encoder (pass 2, plan Decision 12) for `params` over
/// `p`, rebuilt from the same plan and sources: the mixer in one-second blocks from
/// `sample_at(from + k s)`, the report's static gain, then the true-peak limiter when the report
/// says it limited. `sources` are each asset's canonical PCM (the WAV's own samples). Panics
/// unless its BLAKE3 is the report's `mixDigest`, so what the A1 rows compare with is exactly
/// what the encoder was given.
pub fn pass2(
    p: &Project,
    params: &RenderParams,
    sources: &BTreeMap<String, Stereo>,
    report: &ExportReport,
) -> Stereo {
    let plan = eval_audio(p, &params.timeline, params.from, params.to).unwrap();
    let srcs: BTreeMap<String, Box<dyn PcmSource>> = sources
        .iter()
        .map(|(a, s)| (a.clone(), MemSource::boxed(Canonical::Stereo(s.clone()))))
        .collect();
    let mut mixer = Mixer::new(&plan, srcs).unwrap();
    let loudness = &report.audio.loudness;
    let gain = GainDecision {
        gain_db: loudness.gain_db,
        limit: loudness.limited,
        warning: None,
    }
    .linear();
    let mut limiter = loudness
        .limited
        .then(|| Limiter::new(loudness.ceiling.unwrap()));
    let end = audio_sample_at(params.to).unwrap();
    let (mut out, mut block) = (Stereo::default(), Stereo::default());
    for k in 0.. {
        let t = params.from.checked_add(Rational::from_int(k)).unwrap();
        let at = audio_sample_at(t).unwrap();
        if t >= params.to || at >= end {
            break;
        }
        let next = t.checked_add(Rational::from_int(1)).unwrap().min(params.to);
        block.l.clear();
        block
            .l
            .resize((audio_sample_at(next).unwrap() - at) as usize, 0.0);
        mixer.render(&mut block).unwrap();
        for v in block.l.iter_mut().chain(block.r.iter_mut()) {
            *v *= gain;
        }
        if let Some(l) = limiter.as_mut() {
            l.process(&mut block);
        }
        out.l.extend_from_slice(&block.l);
        out.r.extend_from_slice(&block.r);
    }
    if let Some(l) = limiter.as_mut() {
        let mut tail = Stereo::default();
        l.finish(&mut tail);
        out.l.extend_from_slice(&tail.l);
        out.r.extend_from_slice(&tail.r);
    }
    assert_eq!(
        mix_digest(&out),
        report.digests.mix,
        "the rebuilt pass 2 is the mix the encoder was given"
    );
    out
}

/// BLAKE3 over interleaved little-endian `f32` (the report's `mixDigest`).
pub fn mix_digest(x: &Stereo) -> String {
    let mut h = blake3::Hasher::new();
    for (l, r) in x.l.iter().zip(&x.r) {
        h.update(&l.to_le_bytes());
        h.update(&r.to_le_bytes());
    }
    h.finalize().to_hex().to_string()
}

/// An AV1 clip (SVT-AV1, the fixtures' encoder, under the policy's `TestFixture` purpose as
/// `pattern_clip` opens it) of `frames` pictures `picture(i)` at `rate` (CFR: frame `i` at
/// `i / rate`), `size`, written to `path`.
pub fn av1_clip(
    path: &Path,
    size: Size,
    rate: Rational,
    frames: u32,
    picture: impl FnMut(u32) -> Yuv420,
) {
    av1_clip_crf(path, size, rate, frames, ClipSpec::default().crf, picture);
}

/// [`av1_clip`] at SVT-AV1's `crf` (0…63, lower keeps more detail: heavy grain survives a low
/// one), with a hang deadline for the slow calls that takes.
pub fn av1_clip_crf(
    path: &Path,
    size: Size,
    rate: Rational,
    frames: u32,
    crf: u8,
    mut picture: impl FnMut(u32) -> Yuv420,
) {
    let spec = ClipSpec {
        frames,
        size,
        rate,
        keyint: 30,
        crf,
        ..ClipSpec::default()
    };
    let cfg = fin_codecs::EncoderConfig {
        purpose: EncodePurpose::TestFixture,
        ..fixture_config(&spec, VideoCodec::Av1)
    };
    // A low CRF on heavy content takes SVT-AV1 longer per call than a fixture's 4 s deadline.
    let mut enc = fin_codecs::open_encoder(&cfg, &fin_codecs::ProbeResult::software_only())
        .unwrap()
        .with_hang_deadline(std::time::Duration::from_secs(120));
    let packets = encode_all(&mut enc, frames, |i| {
        let p = picture(i);
        RawFrame::i420(size, p.y, p.u, p.v)
    })
    .unwrap();
    let (timescale, tick) = timing(rate);
    let mut w = Mp4Writer::new(Cursor::new(Vec::new()), Mp4Options::default()).unwrap();
    let track = w
        .add_video(VideoTrackConfig {
            config: enc.config().unwrap(),
            coded: size,
            timescale,
            rotation: fin_media::Rotation::R0,
            pixel_aspect: Rational::from_int(1),
            colour: spec.colour,
            hdr: None,
        })
        .unwrap();
    for (k, pk) in packets.iter().enumerate() {
        let t = k as i64 * i64::from(tick);
        w.write(track, &pk.data, t, t, tick, pk.keyframe).unwrap();
    }
    std::fs::write(path, w.finish().unwrap().into_inner()).unwrap();
}

/// This machine's capability answer (its own probe), with each hardware video encoder of
/// `codec` (`gpu`, or the row's `hw`) carrying a passed export check under this worker's
/// check version, as `finisherd` fills it once `media.encoderQuality` passed it (OD4, 6E
/// Task 31). `passed: false` leaves the encoders unchecked (`qualityCheck` still set).
pub fn answer(codec: VideoCodec, passed: bool) -> fin_media::jobs::MediaCapabilities {
    use fin_media::backend::VendorClass;
    use fin_media::jobs::{ExportQuality, MediaCapabilities, WorkerInfo, WorkerSandbox};
    let r = fin_codecs::probe::capabilities();
    let mut caps = MediaCapabilities {
        codecs: r.codecs.clone(),
        audio: r.audio.clone(),
        encoders: r.encoders.clone(),
        excluded: r.excluded.clone(),
        dropped: r.dropped.clone(),
        provisional: r.provisional,
        gpu: None,
        worker: WorkerInfo {
            version: "test".into(),
            render_version: fin_media::RENDER_VERSION,
            sandbox: WorkerSandbox::None,
            shader_digest: None,
            quality_check: Some(fin_media::jobs::QUALITY_CHECK_VERSION),
        },
    };
    if passed {
        for e in (caps.encoders.iter_mut())
            .filter(|e| e.codec == codec && (e.hw || e.class == VendorClass::Gpu))
        {
            e.export_quality = Some(ExportQuality {
                pass: true,
                psnr: 45.0,
                ssim: 0.99,
                at: "2026-11-19T12:00:00Z".into(),
                guidance: None,
            });
        }
    }
    caps
}

/// `p` with the encoder plan `prepare` hands the worker on this machine after each hardware
/// encoder of its codec passed its check ([`answer`]): the qualified candidates and the ones
/// the chooser took as software (6E Task 31).
pub fn qualified(mut p: RenderParams) -> RenderParams {
    use fin_media::export::choose::{self, CapsView, Os};
    let caps = answer(p.template.video.codec, true);
    let purpose = p.purpose.encode_purpose();
    let e = choose::encoders_for(&p.template, &CapsView::V2(&caps), Os::current(), purpose)
        .unwrap_or_else(|e| panic!("this machine cannot export {}: {e:?}", p.template.name));
    p.qualified = e.video.qualified();
    p.software = Some(e.video.software());
    p
}

/// `media.encoderQuality` (6E Task 30) run for `encoders` on a warm worker, as `finisherd`
/// submits it: the real check of this machine's encoders, never a fake verdict.
pub fn quality_check(encoders: &[(&str, VideoCodec)]) -> fin_media::jobs::EncoderQualityResult {
    let refs: Vec<_> = (encoders.iter())
        .map(|(b, c)| serde_json::json!({ "backend": b, "codec": c }))
        .collect();
    let mut w = spawn_with(&["media", "--warm"], &worker_env());
    w.hello();
    let job = Job::new();
    let start = job.start(
        "media.encoderQuality",
        serde_json::json!({ "encoders": refs }),
        &[],
    );
    w.send(&HostMsg::Start(start));
    serde_json::from_value(w.drive(no_calls).result().clone()).unwrap()
}

/// This machine's answer with each hardware encoder of `codec` carrying the `exportQuality` its
/// real check gave ([`quality_check`]), as `finisherd` fills it from its server data (6E Task
/// 34), and the checks themselves.
pub fn checked_answer(
    codec: VideoCodec,
) -> (
    fin_media::jobs::MediaCapabilities,
    Vec<fin_media::jobs::EncoderCheck>,
) {
    use fin_media::backend::VendorClass;
    use fin_media::jobs::ExportQuality;
    let mut caps = answer(codec, false);
    let hardware: Vec<String> = (caps.encoders.iter())
        .filter(|e| e.codec == codec && (e.hw || e.class == VendorClass::Gpu))
        .map(|e| e.backend.clone())
        .collect();
    let refs: Vec<_> = hardware.iter().map(|b| (b.as_str(), codec)).collect();
    let checks = if refs.is_empty() {
        Vec::new()
    } else {
        quality_check(&refs).checks
    };
    for e in (caps.encoders.iter_mut()).filter(|e| hardware.contains(&e.backend)) {
        let c = (checks.iter()).find(|c| c.backend == e.backend && c.codec == e.codec);
        e.export_quality = c.and_then(|c| {
            let w = c.worst?;
            Some(ExportQuality {
                pass: c.pass,
                psnr: w.psnr,
                ssim: w.ssim,
                at: "2026-11-25T12:00:00Z".into(),
                guidance: None,
            })
        });
    }
    (caps, checks)
}

/// `p` with the encoder plan `prepare` hands the worker once this machine's real check ran on
/// each hardware encoder of its codec ([`checked_answer`]).
pub fn qualified_by_check(mut p: RenderParams) -> RenderParams {
    use fin_media::export::choose::{self, CapsView, Os};
    let (caps, checks) = checked_answer(p.template.video.codec);
    let purpose = p.purpose.encode_purpose();
    let e = choose::encoders_for(&p.template, &CapsView::V2(&caps), Os::current(), purpose)
        .unwrap_or_else(|e| {
            panic!(
                "this machine cannot export {} after its check ({checks:?}): {e:?}",
                p.template.name
            )
        });
    p.qualified = e.video.qualified();
    p.software = Some(e.video.software());
    p
}

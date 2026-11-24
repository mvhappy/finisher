//! `media.render` v1 (6E plan Task 12; Decisions 12–15, 20) in a real `fin-workers media`
//! process, driven over the envelope as a host drives it: a 6 s project of two clips with a
//! dissolve over an AV1 pattern clip and a WAV, exported with `av1-web` (SVT-AV1 + Opus) into
//! `out/export.mp4`, verified by the worker and answered as the export report; `--replay` of the
//! job directory; the QA purpose; and the `test-hooks` faults (`start.job.extra.testFaults`): a
//! dropped last video packet (verify), a full disk on each output (typed, nothing left in
//! `out/`). GPU tests pick the adapter with `FIN_GPU` and skip without one unless
//! `FIN_REQUIRE_GPU=1`.
// Tests build fixtures and read outputs by path (`scripts/clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

mod media_support;
mod support;

use std::fs::File;
use std::path::{Path, PathBuf};

use fin_codecs::FrameReader;
use fin_codecs::audio::testing::wav::{WavFormat, wav};
use fin_codecs::fixture::{ClipSpec, pattern_clip};
use fin_container::{Demuxer, Limits};
use fin_core::eval::{eval_audio, eval_frame};
use fin_core::{
    AssetAdd, AudioInfo, Curve, InsertMode, ItemBody, ItemInsert, MemIds, Op, Project, Rational,
    Resolution, SCHEMA_VERSION, TransitionKind, TransitionSet, Tx, VideoInfo, apply_internal,
    new_project,
};
use fin_jobs::HostMsg;
use fin_media::export::template::find;
use fin_media::jobs::render::ExportReport;
use fin_media::jobs::{
    JobSnapshot, MANIFEST_VERSION, ManifestAsset, ManifestFonts, OriginalFile, PlanSample,
    RenderManifest, RenderParams, RenderPurpose, RenderRange, RenderResult, audio_plan_hash,
};
use fin_media::testing::read_id_y;
use fin_media::{Matrix, Primaries, Range, Size, Transfer, VideoCodec, frame_at};
use media_support::{gpu_or_skip, plan_hash, worker_env};
use serde_json::{Value, json};
use support::{Job, Run, expect_of, no_calls, spawn_with};

const KIND: &str = "media.render";
const FILES: [&str; 3] = ["in/snapshot.json", "in/manifest.json", "out/"];
const SIZE: Size = Size::new(320, 180);
/// The pattern clip: 5 s at 30 fps.
const CLIP_FRAMES: u32 = 150;

fn s(n: i64) -> Rational {
    Rational::from_int(n)
}

/// The project: `$c1` over `[0, 3)` from source 0 and `$c2` over `[3, 6)` from source 1 on
/// `t1`, a 1 s dissolve on the cut, and a −20 dBFS 1 kHz WAV on `t2` over `[0, 6)`.
struct Fixture {
    _dir: tempfile::TempDir,
    av1: PathBuf,
    wav: PathBuf,
    project: Project,
    ids: [String; 2],
}

fn tx(ops: Vec<Op>) -> Tx {
    Tx {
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
    }
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let av1 = root.join("pattern.mp4");
    let spec = ClipSpec {
        frames: CLIP_FRAMES,
        size: SIZE,
        keyint: 30,
        ..ClipSpec::default()
    };
    std::fs::write(&av1, pattern_clip(&spec).unwrap()).unwrap();
    let wav_path = root.join("tone.wav");
    let mut pcm = Vec::new();
    for i in 0..6 * 48_000 {
        let v = (0.1414 * (std::f64::consts::TAU * 1000.0 * i as f64 / 48_000.0).sin()) as f32;
        pcm.extend([v, v]);
    }
    std::fs::write(&wav_path, wav(&pcm, 2, 48_000, WavFormat::F32, None)).unwrap();
    let clip = |id: &str, track: &str, at: i64, asset: &str, secs: i64, source_in: i64| -> Op {
        ItemInsert {
            id: id.into(),
            track: track.into(),
            at: s(at),
            duration: s(secs),
            mode: InsertMode::Overwrite,
            body: ItemBody::Clip {
                asset: asset.into(),
                source_in: s(source_in),
                speed: s(1),
            },
        }
        .into()
    };
    let ops = vec![
        AssetAdd::media(
            "$v",
            fin_core::AssetLocation::legacy(av1.to_str().unwrap()),
            Rational::new(i64::from(CLIP_FRAMES), 30).unwrap(),
            Some(VideoInfo {
                width: SIZE.width,
                height: SIZE.height,
                rate: s(30),
                display: None,
                rotation: None,
                pixel_aspect: None,
            }),
            None,
            "fp-av1",
        )
        .into(),
        AssetAdd::media(
            "$a",
            fin_core::AssetLocation::legacy(wav_path.to_str().unwrap()),
            s(6),
            None,
            Some(AudioInfo {
                sample_rate: 48_000,
                channels: 2,
            }),
            "fp-wav",
        )
        .into(),
        clip("$c1", "t1", 0, "$v", 3, 0),
        clip("$c2", "t1", 3, "$v", 3, 1),
        TransitionSet {
            id: "$x".into(),
            track: "t1".into(),
            between: ["$c1".into(), "$c2".into()],
            kind: TransitionKind::Dissolve.into(),
            duration: s(1),
            curve: Curve::Linear,
            params: Default::default(),
        }
        .into(),
        clip("$s", "t2", 0, "$a", 6, 0),
    ];
    let mut p = new_project("p1".into(), "Render".into(), s(30)).unwrap();
    p.timelines[0].resolution = Resolution {
        width: SIZE.width,
        height: SIZE.height,
    };
    let project = apply_internal(&p, &tx(ops), &mut MemIds::after(&p))
        .unwrap()
        .project;
    let id_of = |path: &Path| {
        let a = project
            .assets
            .values()
            .find(|a| a.location.path == path.to_str().unwrap());
        a.unwrap().id.clone()
    };
    Fixture {
        ids: [id_of(&av1), id_of(&wav_path)],
        _dir: dir,
        av1,
        wav: wav_path,
        project,
    }
}

fn original(p: &Path) -> OriginalFile {
    let e = serde_json::to_value(expect_of(p)).unwrap();
    OriginalFile {
        path: p.to_str().unwrap().into(),
        size: e["size"].as_u64().unwrap(),
        mtime_ns: e["mtimeNs"].as_str().unwrap().into(),
        file_id: e.get("fileId").and_then(Value::as_str).map(str::to_owned),
    }
}

impl Fixture {
    fn manifest(&self) -> RenderManifest {
        let asset = |id: &str, fp: &str, p: &Path| ManifestAsset {
            asset: id.into(),
            kind: fin_core::AssetKind::Media,
            fingerprint: fp.into(),
            original: Some(original(p)),
            proxies: Vec::new(),
            refused: None,
        };
        RenderManifest {
            version: MANIFEST_VERSION,
            assets: vec![
                asset(&self.ids[0], "fp-av1", &self.av1),
                asset(&self.ids[1], "fp-wav", &self.wav),
            ],
            fonts: ManifestFonts::default(),
            pcm: Default::default(),
        }
    }

    /// `[from, to)` with `av1-web`, the plan samples and the audio plan the host's `prepare`
    /// computes.
    fn params(&self, from: Rational, to: Rational, purpose: RenderPurpose) -> RenderParams {
        let range = RenderRange::of(from, to, s(30), s(6)).unwrap();
        RenderParams {
            project_id: "p1".into(),
            branch: "main".into(),
            rev: 1,
            facts_digest: "0".repeat(64),
            timeline: "tl1".into(),
            from,
            to,
            template: find("av1-web").unwrap().clone(),
            pack: None,
            purpose,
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
                        blake3: plan_hash(&eval_frame(&self.project, "tl1", at, None).unwrap()),
                    }
                })
                .collect(),
            qualified: vec![],
            software: None,
            audio_plan: Some(audio_plan_hash(
                &eval_audio(&self.project, "tl1", from, to).unwrap(),
            )),
        }
    }

    fn job(&self) -> Job {
        let job = Job::new();
        let snapshot = JobSnapshot {
            branch: "main".into(),
            rev: 1,
            project: self.project.clone(),
        };
        std::fs::write(
            job.path("in/snapshot.json"),
            serde_json::to_vec(&snapshot).unwrap(),
        )
        .unwrap();
        std::fs::write(
            job.path("in/manifest.json"),
            serde_json::to_vec(&self.manifest()).unwrap(),
        )
        .unwrap();
        job
    }

    /// The source frame the AV1 clip shows at timeline time `t` outside the dissolve.
    fn expected_frame(&self, t: Rational) -> u32 {
        let plan = eval_frame(&self.project, "tl1", t, None).unwrap();
        assert_eq!(plan.layers.len(), 1, "outside the dissolve at {t}");
        let src = plan.layers[0].source.as_ref().unwrap();
        let reader = FrameReader::open(
            File::open(&self.av1).unwrap(),
            &Limits::default(),
            &fin_codecs::ProbeResult::software_only(),
        )
        .unwrap();
        frame_at(reader.table(), src.time).index as u32
    }
}

/// Runs the kind once on a fresh worker, `faults` as `start.job.extra.testFaults`.
fn render(job: &Job, params: &RenderParams, faults: Option<Value>) -> Run {
    render_with(job, params, faults.map(|f| json!({ "testFaults": f })), &[])
}

/// Runs the kind once on a fresh worker with `extra` and `env` added to the worker's own.
fn render_with(
    job: &Job,
    params: &RenderParams,
    extra: Option<Value>,
    env: &[(&'static str, String)],
) -> Run {
    let mut worker_env = worker_env();
    worker_env.extend_from_slice(env);
    let mut p = spawn_with(&["media"], &worker_env);
    let hello = p.hello();
    assert!(
        hello.kinds.iter().any(|k| k.kind == KIND && k.version == 1),
        "hello lists media.render v1: {:?}",
        hello.kinds
    );
    let mut start = job.start(KIND, serde_json::to_value(params).unwrap(), &FILES);
    start.job.extra = extra;
    p.send(&HostMsg::Start(start));
    p.drive(no_calls)
}

fn report(run: &Run) -> ExportReport {
    let r: RenderResult = serde_json::from_value(run.result().clone()).unwrap();
    r.report
}

fn out_files(job: &Job) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(job.out())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

fn decoded_ids(path: &Path) -> Vec<Option<u32>> {
    let mut r = FrameReader::open(
        File::open(path).unwrap(),
        &Limits::default(),
        &fin_codecs::ProbeResult::software_only(),
    )
    .unwrap();
    (0..r.table().len())
        .map(|i| {
            let f = r.frame(i).unwrap();
            let p = &f.planes[0];
            let y: Vec<u8> = (0..p.height as usize)
                .flat_map(|row| p.data[row * p.stride..row * p.stride + p.width as usize].to_vec())
                .collect();
            read_id_y(&y, p.width, p.height)
        })
        .collect()
}

#[test]
fn render_end_to_end_av1_web() {
    if !gpu_or_skip("render_end_to_end_av1_web") {
        return;
    }
    let fx = fixture();
    let params = fx.params(s(0), s(6), RenderPurpose::Export);
    let job = fx.job();
    let run = render(&job, &params, None);
    let r = report(&run);
    // The range: N = 180 frames, 288 000 samples, the start exact.
    assert_eq!(r.frames, 180);
    assert_eq!(r.verify.frames, 180);
    assert_eq!(r.verify.samples, 288_000);
    assert_eq!(r.duration, s(6));
    assert_eq!(r.rate, s(30));
    assert_eq!(r.size, SIZE);
    assert!(r.av_offset_samples <= 0.5);
    assert_eq!((r.range.from, r.range.to), (s(0), s(6)));
    // The encoders and the template.
    assert_eq!(r.template.name, "av1-web");
    assert_eq!(r.purpose, RenderPurpose::Export);
    assert_eq!(r.video.codec, VideoCodec::Av1);
    assert_eq!(r.video.encoder, "svt-av1");
    assert_eq!(r.audio.encoder, "libopus");
    assert_eq!(serde_json::to_value(r.video.class).unwrap(), "software");
    assert!(!r.video.hw);
    assert_eq!(r.video.level, None);
    assert!(r.fell_back.is_empty());
    // Loudness: −14 LUFS reached, A1 on the decoded file.
    let after = r.audio.loudness.after.integrated.unwrap();
    assert!((after + 14.0).abs() <= 0.1, "{after}");
    let lu = r.verify.loudness_lu.unwrap();
    assert!(lu.abs() <= 0.1, "A1: {lu} LU");
    // Quality of the first and last frames at T5, and no warning.
    for q in [r.verify.first, r.verify.last] {
        assert!(q.psnr.is_none_or(|p| p >= 38.0), "{q:?}");
        assert!(q.ssim >= 0.97, "{q:?}");
    }
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    // The digests, the versions and the plan samples.
    for d in [&r.digests.plan, &r.digests.render, &r.digests.mix] {
        assert_eq!(d.len(), 64);
    }
    assert_eq!(r.render_version, fin_media::RENDER_VERSION);
    assert_eq!(r.audio_version, fin_media::AUDIO_VERSION);
    assert_eq!(r.plan_samples, params.plan_samples);
    assert_eq!((r.rev, r.branch.as_str()), (1, "main"));
    assert_eq!(r.file.path.as_deref(), Some("out/export.mp4"));
    assert!(!r.file.external);
    // Progress in every phase, the scratch gone: only the export is in `out/`.
    for phase in ["mixMeasure", "mixEncode", "video", "verify"] {
        assert!(
            run.phases.iter().any(|p| p.as_deref() == Some(phase)),
            "{phase}: {:?}",
            run.phases
        );
    }
    assert_eq!(out_files(&job), ["export.mp4"]);

    // The file: moov first, two tracks, BT.709 limited, frame ids exact outside the dissolve.
    let path = job.out().join("export.mp4");
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(&bytes[4..8], b"ftyp");
    let d = Demuxer::open(File::open(&path).unwrap(), &Limits::default()).unwrap();
    assert!(d.audio().is_some());
    let c = d.video().unwrap().colour;
    assert_eq!(
        (c.primaries, c.transfer, c.matrix, c.range),
        (
            Primaries::Bt709,
            Transfer::Bt709,
            Matrix::Bt709,
            Range::Limited
        )
    );
    let ids = decoded_ids(&path);
    assert_eq!(ids.len(), 180);
    for (n, id) in ids.iter().enumerate() {
        let t = Rational::new(n as i64, 30).unwrap();
        if t >= Rational::new(5, 2).unwrap() && t < Rational::new(7, 2).unwrap() {
            continue; // the dissolve blends two frames
        }
        assert_eq!(*id, Some(fx.expected_frame(t)), "frame {n} at {t}");
    }
}

#[test]
fn report_blake3_matches_file() {
    if !gpu_or_skip("report_blake3_matches_file") {
        return;
    }
    let fx = fixture();
    let params = fx.params(s(1), s(2), RenderPurpose::Export);
    let job = fx.job();
    let r = report(&render(&job, &params, None));
    let bytes = std::fs::read(job.out().join("export.mp4")).unwrap();
    assert_eq!(r.bytes, bytes.len() as u64);
    assert_eq!(r.blake3, blake3::hash(&bytes).to_hex().to_string());
    assert_eq!(r.frames, 30);
    assert_eq!(r.verify.samples, 48_000);
}

#[test]
fn verify_loudness_a1() {
    if !gpu_or_skip("verify_loudness_a1") {
        return;
    }
    let fx = fixture();
    let params = fx.params(s(0), s(3), RenderPurpose::Export);
    let job = fx.job();
    let r = report(&render(&job, &params, None));
    // The test's own decode of the file, measured: within 0.1 LU of pass 2.
    let mut rd = fin_codecs::audio::AudioReader::open(
        File::open(job.out().join("export.mp4")).unwrap(),
        &fin_codecs::audio::AudioLimits::default(),
    )
    .unwrap();
    let mut meter = fin_audio::loudness::Meter::new(2);
    let mut samples = 0u64;
    while let Some(d) = rd.next().unwrap() {
        let mut st = fin_audio::Stereo::default();
        for c in d.interleaved.chunks(2) {
            st.l.push(c[0]);
            st.r.push(c[1]);
        }
        samples += st.l.len() as u64;
        meter.push(&st);
    }
    assert_eq!(samples, 144_000);
    let decoded = meter.measured().integrated.unwrap();
    let pass2 = r.audio.loudness.after.integrated.unwrap();
    assert!((decoded - pass2).abs() <= 0.1, "{decoded} vs {pass2}");
    assert!((r.verify.loudness_lu.unwrap() - (decoded - pass2)).abs() < 1e-6);
}

#[test]
fn qa_render_purpose() {
    if !gpu_or_skip("qa_render_purpose") {
        return;
    }
    let fx = fixture();
    let params = fx.params(s(0), s(1), RenderPurpose::QaRender);
    let job = fx.job();
    let r = report(&render(&job, &params, None));
    assert_eq!(r.purpose, RenderPurpose::QaRender);
    assert_eq!(r.video.encoder, "svt-av1");
}

#[test]
fn verify_structural_mismatch_fails() {
    if !gpu_or_skip("verify_structural_mismatch_fails") {
        return;
    }
    let fx = fixture();
    let params = fx.params(s(0), s(1), RenderPurpose::Export);
    let job = fx.job();
    let run = render(&job, &params, Some(json!({ "dropLastVideoPacket": true })));
    let e = run.error();
    assert_eq!(e.code, "ENCODE_FAILED", "{e:?}");
    assert_eq!(e.details["reason"], "verify");
    assert_eq!(e.details["what"], "frames");
    assert!(out_files(&job).is_empty(), "{:?}", out_files(&job));
}

#[test]
fn disk_full_typed_nothing_committed() {
    if !gpu_or_skip("disk_full_typed_nothing_committed") {
        return;
    }
    let fx = fixture();
    let params = fx.params(s(0), s(1), RenderPurpose::Export);
    for (fault, what) in [("audio", "audio"), ("video", "video")] {
        let job = fx.job();
        let run = render(&job, &params, Some(json!({ "failWrite": fault })));
        let e = run.error();
        assert_eq!(e.code, "ENCODE_FAILED", "{fault}: {e:?}");
        assert_eq!(e.details["reason"], "io", "{fault}: {e:?}");
        assert_eq!(e.details["what"], what, "{fault}: {e:?}");
        #[cfg(target_os = "linux")]
        assert!(
            e.message.contains("No space left"),
            "{fault}: {}",
            e.message
        );
        assert!(out_files(&job).is_empty(), "{fault}: {:?}", out_files(&job));
    }
}

#[test]
fn render_refuses_a_proxy_and_a_bad_audio_plan() {
    let fx = fixture();
    // A render manifest that lists a proxy, refused before anything is read (owner answer 4).
    let job = fx.job();
    let mut m = fx.manifest();
    m.assets[0].proxies = vec![fin_media::jobs::ManifestProxy {
        tier: fin_media::jobs::ProxyTier::Preview,
        key: "ab".repeat(32),
        dir: job.path("in").to_str().unwrap().into(),
        codec: fin_media::jobs::ProxyCodec::Av1,
    }];
    std::fs::write(
        job.path("in/manifest.json"),
        serde_json::to_vec(&m).unwrap(),
    )
    .unwrap();
    let e = render(&job, &fx.params(s(0), s(1), RenderPurpose::Export), None)
        .error()
        .clone();
    assert_eq!(e.code, "PLAN_MISMATCH", "{e:?}");
    assert_eq!(e.details["reason"], "proxyInRender");
    assert!(out_files(&job).is_empty());
    // An audio plan that is not the worker's.
    let mut params = fx.params(s(0), s(1), RenderPurpose::Export);
    params.audio_plan = Some("f".repeat(64));
    let job = fx.job();
    let e = render(&job, &params, None).error().clone();
    assert_eq!(e.code, "PLAN_MISMATCH", "{e:?}");
    assert_eq!(e.details["reason"], "hash");
    assert_eq!(e.details["what"], "audio");
    // None at all.
    params.audio_plan = None;
    let e = render(&fx.job(), &params, None).error().clone();
    assert_eq!(e.details["reason"], "noSample", "{e:?}");
    // Bad params are typed before anything is read.
    let mut bad = fx.params(s(0), s(1), RenderPurpose::Export);
    bad.out_name = "../x.mp4".into();
    let e = render(&fx.job(), &bad, None).error().clone();
    assert_eq!(e.code, "JOB_PARAMS_INVALID", "{e:?}");
    assert!(out_files(&job).is_empty());
}

#[test]
fn replay_reproduces_digests() {
    if !gpu_or_skip("replay_reproduces_digests") {
        return;
    }
    let fx = fixture();
    let params = fx.params(s(2), s(4), RenderPurpose::Export);
    let hosted = report(&render(&fx.job(), &params, None));
    let job = fx.job();
    std::fs::write(
        job.path("in/params.json"),
        serde_json::to_vec(&params).unwrap(),
    )
    .unwrap();
    let out = std::process::Command::new(support::BIN)
        .args([
            "media",
            "--replay",
            job.dir.path().to_str().unwrap(),
            "--originals-anywhere",
        ])
        .env_clear()
        .envs(worker_env())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
    let got: RenderResult = serde_json::from_value(answer["result"].clone()).unwrap();
    assert_eq!(got.report.digests, hosted.digests);
    assert_eq!(got.report.frames, hosted.frames);
    assert!(job.out().join("export.mp4").exists());
    // A leftover output is refused, never replaced.
    let again = std::process::Command::new(support::BIN)
        .args([
            "media",
            "--replay",
            job.dir.path().to_str().unwrap(),
            "--originals-anywhere",
        ])
        .env_clear()
        .envs(worker_env())
        .output()
        .unwrap();
    assert_eq!(again.status.code(), Some(1));
}

/// Every decoder and the encoder open from what the capability report kept (`warm.backends`,
/// `start.job.extra.avoid`), never the whole machine (`warm.probe`): a worker with a
/// VideoToolbox-named AV1 decoder first that fails every packet (`FIN_TEST_FAKE_DECODER`, as
/// `tests/media_avoid.rs`) renders and verifies with dav1d when told to avoid it; the control,
/// not told, fails on the fake.
#[test]
fn render_opens_from_the_reports_backends() {
    if !gpu_or_skip("render_opens_from_the_reports_backends") {
        return;
    }
    let fx = fixture();
    let params = fx.params(s(0), s(1), RenderPurpose::Export);
    let fake = [("FIN_TEST_FAKE_DECODER", "videotoolbox:av1".to_string())];
    let avoid = json!({ "avoid": { "decoders": [{ "backend": "videotoolbox", "codec": "av1" }] } });
    let job = fx.job();
    let run = render_with(&job, &params, Some(avoid), &fake);
    let r = report(&run);
    assert_eq!(r.frames, 30);
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    // The control: the fake decodes the sources (or the verification) and fails.
    let job = fx.job();
    let run = render_with(&job, &params, None, &fake);
    assert!(matches!(run.end, support::End::Error(_)), "{:?}", run.end);
    assert!(out_files(&job).is_empty(), "{:?}", out_files(&job));
}

/// 6E Task 16: with `start.diagnostics` on, the result carries `job.done`'s `media` object (the
/// first source decoded, the video encoder, the template frame, `N`) and every stage of the
/// export goes out as `render.stats`, by its backend; with it off, neither. Nothing names a path.
#[test]
fn render_stats_export_phases() {
    if !gpu_or_skip("render_stats_export_phases") {
        return;
    }
    use fin_core::events::payloads::{CopyPath, JobMedia, ResolutionBucket};
    use fin_core::events::{decode_payload, kind};
    let fx = fixture();
    let params = fx.params(s(0), s(1), RenderPurpose::Export);
    let run_with = |diagnostics: bool| {
        let job = fx.job();
        let mut p = spawn_with(&["media"], &worker_env());
        p.hello();
        let mut start = job.start(KIND, serde_json::to_value(&params).unwrap(), &FILES);
        start.diagnostics = diagnostics;
        p.send(&HostMsg::Start(start));
        (p.drive(no_calls), job)
    };
    let (run, _job) = run_with(true);
    let r = report(&run);
    let m: JobMedia = serde_json::from_value(run.result()["media"].clone())
        .unwrap_or_else(|e| panic!("{e}: {}", run.result()));
    let (decoder, _, decoder_hw) = media_support::av1_decoder();
    assert_eq!((m.codec.as_str(), m.backend.as_str()), ("av1", decoder));
    assert_eq!(m.hw, decoder_hw);
    assert_eq!(m.frames, 30);
    assert_eq!(
        m.resolution,
        ResolutionBucket::of(r.size.width, r.size.height)
    );
    assert!(!m.cache_hit);
    assert_eq!(m.copy_path, CopyPath::Copy);
    assert!(m.rt_factor_milli > 0, "{m:?}");
    let e = m.encoder.expect("a render names its video encoder");
    assert_eq!(
        (e.codec.as_str(), e.backend.as_str(), e.hw),
        ("av1", "svt-av1", false)
    );
    // Every stage, by backend; each payload decodes as `render.stats` v1.
    let spec = kind("render.stats", 1).unwrap();
    let mut rows: Vec<(String, String, u64)> = Vec::new();
    for v in run.diags("render.stats") {
        decode_payload(spec, v).unwrap_or_else(|e| panic!("{e}: {v}"));
        rows.push((
            v["phase"].as_str().unwrap().into(),
            v["backend"].as_str().unwrap().into(),
            v["histogram"]["count"].as_u64().unwrap(),
        ));
    }
    let count = |phase: &str, backend: &str| -> u64 {
        rows.iter()
            .filter(|(p, b, _)| p == phase && b == backend)
            .map(|(_, _, n)| n)
            .sum()
    };
    let gpu = rows
        .iter()
        .find(|(p, _, _)| p == "composite")
        .map(|(_, b, _)| b.clone())
        .unwrap_or_else(|| panic!("no composite row: {rows:?}"));
    assert_ne!(gpu, "other", "{rows:?}");
    // One clip, no dissolve in [0, 1): one decode per frame.
    assert_eq!(count("decode", decoder), 30, "{rows:?}");
    assert_eq!(count("composite", &gpu), 30, "{rows:?}");
    assert_eq!(count("readback", &gpu), 30, "{rows:?}");
    // A row per frame and one for the end of the stream.
    assert_eq!(count("encode", "svt-av1"), 31, "{rows:?}");
    // One block in each of the two mixes; the WAV is decoded by symphonia.
    assert_eq!(count("decodeAudio", "symphonia"), 2, "{rows:?}");
    assert_eq!(count("mix", "symphonia"), 2, "{rows:?}");
    // Pass 2's block and the encoder's flush.
    assert_eq!(
        count("encodeAudio", r.audio.encoder.as_str()),
        2,
        "{rows:?}"
    );
    let total: u64 = rows.iter().map(|(_, _, n)| n).sum();
    assert_eq!(total, 30 * 3 + 31 + 2 + 2 + 2, "nothing else: {rows:?}");
    // Nothing the worker sent for diagnostics names the fixture's folder or its files.
    let mut sent = run.result()["media"].to_string();
    for v in run.diags("render.stats") {
        sent.push_str(&v.to_string());
    }
    let dir = fx.av1.parent().unwrap().to_str().unwrap();
    assert!(
        !sent.contains(dir) && !sent.contains("pattern.mp4") && !sent.contains("tone.wav"),
        "{sent}"
    );

    let (off, _job) = run_with(false);
    assert!(off.result().get("media").is_none(), "{}", off.result());
    assert!(off.diags("render.stats").is_empty());
}

/// Task 16 review: `job.done.media.hw` is the decoder that opened, not the one first in line.
/// A hardware decoder that fails to open (a fake, test-hooks) gives way to the next in line, and
/// the entry says so: that backend and whether it is hardware (dav1d, `hw: false`, unless the
/// OS decodes AV1 itself).
#[test]
fn job_media_hw_is_the_decoder_that_opened() {
    if !gpu_or_skip("job_media_hw_is_the_decoder_that_opened") {
        return;
    }
    let fx = fixture();
    let params = fx.params(s(0), s(1), RenderPurpose::Export);
    let job = fx.job();
    // VideoToolbox decodes AV1 itself on Apple M3 and later (#233): there the fake takes another
    // hardware name of its class (`os`, tried in probe order before the real one), so the real
    // VideoToolbox is next in line and tells the two apart.
    #[cfg(target_os = "macos")]
    let vt_av1 = fin_codecs::apple::av1_decode_available();
    #[cfg(not(target_os = "macos"))]
    let vt_av1 = false;
    let fake = if vt_av1 { "mf-ms" } else { "videotoolbox" };
    let mut env = worker_env();
    env.push(("FIN_TEST_FAKE_DECODER", format!("{fake}:av1:failOpen")));
    let mut p = spawn_with(&["media"], &env);
    p.hello();
    let mut start = job.start(KIND, serde_json::to_value(&params).unwrap(), &FILES);
    start.diagnostics = true;
    p.send(&HostMsg::Start(start));
    let run = p.drive(no_calls);
    assert_eq!(report(&run).frames, 30);
    let media = &run.result()["media"];
    assert_eq!(media["codec"], "av1", "{media}");
    // The next in line opened: Microsoft's decoder on Windows (DXVA, hardware) where its AV1
    // extension is installed, VideoToolbox (hardware) on a Mac that decodes AV1, else dav1d
    // (software).
    #[cfg(windows)]
    let mf_av1 = fin_codecs::mf::decodes(fin_media::VideoCodec::Av1);
    #[cfg(not(windows))]
    let mf_av1 = false;
    let (backend, hw) = if mf_av1 {
        ("mf-ms", true)
    } else if vt_av1 {
        ("videotoolbox", true)
    } else {
        ("dav1d", false)
    };
    assert_eq!(media["backend"], backend, "{media}");
    assert_eq!(media["hw"], hw, "{media}");
    // Where the real decoder next in line is hardware too, the fake must have been tried: one
    // that opens but fails every packet ends the job (review of #233).
    if vt_av1 {
        let job = fx.job();
        let mut env = worker_env();
        env.push(("FIN_TEST_FAKE_DECODER", format!("{fake}:av1")));
        let mut p = spawn_with(&["media"], &env);
        p.hello();
        let start = job.start(KIND, serde_json::to_value(&params).unwrap(), &FILES);
        p.send(&HostMsg::Start(start));
        let e = p.drive(no_calls).error().clone();
        assert_eq!(
            (e.code.as_str(), &e.details["backend"]),
            ("DECODE_FAILED", &json!(fake)),
            "{e:?}"
        );
    }
}

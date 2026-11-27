//! A timing of the real `media.proxy` 540 job, stage by stage (#113): a 1080p30 AV1 pattern
//! clip (900 frames, `FIN_BENCH_FRAMES` to change) made into a scrub proxy through the worker
//! with diagnostics on, once per proxy codec the host can encode (AV1: SVT-AV1 or a hardware
//! encoder the worker puts first; H.264: VideoToolbox, Media Foundation, VA-API or NVENC, skipped
//! where there is none). The worker keeps each `render.stats` sample exactly
//! (`FIN_TEST_STAGE_TIMES=1`, test-hooks builds), so the table gives per stage (decode;
//! composite: upload and scale; readback: the NV12 planes' map and copy out, none on the CPU
//! scale path; encode: the handoff to the encoder's session on the job thread) the total, the
//! mean and the p95 per frame, with the wall time and the real-time factor.
//! Ignored: run it by hand (a GPU adapter is needed, `FIN_GPU` as for the other GPU tests),
//! `cargo test --release -p fin-workers --test media_proxy_bench -- --ignored --nocapture`.
// Tests build fixtures and read outputs by path (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

mod media_support;
mod support;

use std::fmt::Write as _;
use std::path::PathBuf;
use std::time::Instant;

use fin_codecs::fixture::{ClipSpec, pattern_clip};
use fin_core::Rational;
use fin_jobs::HostMsg;
use fin_media::Size;
use fin_media::jobs::{
    InputName, MANIFEST_VERSION, ManifestAsset, ManifestFonts, ProxyCodec, ProxyParams,
    ProxyResult, ProxySourceAudio, ProxyTier, RenderManifest, proxy_key,
};
use media_support::{av1_decoder, gpu_or_skip, worker_env};
use support::{End, Ev, Job, Run, binding, bound_file, no_calls, spawn_with, write_manifest};

const RATE: i64 = 30;
/// The stages in the order a frame passes them.
const STAGES: [&str; 4] = ["decode", "composite", "readback", "encode"];

fn frames() -> u32 {
    std::env::var("FIN_BENCH_FRAMES").ok().map_or(900, |v| {
        v.parse().expect("FIN_BENCH_FRAMES is a frame count")
    })
}

/// A 1080p30 AV1 pattern clip of `frames` in a fresh directory.
fn clip(frames: u32) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = std::fs::canonicalize(dir.path()).unwrap().join("clip.mp4");
    let spec = ClipSpec {
        frames,
        size: Size::new(1920, 1080),
        rate: Rational::from_int(RATE),
        keyint: RATE as u32,
        ..ClipSpec::default()
    };
    std::fs::write(&path, pattern_clip(&spec).unwrap()).unwrap();
    (dir, path)
}

fn job_for(path: &std::path::Path) -> Job {
    let job = Job::new();
    let m = RenderManifest {
        version: MANIFEST_VERSION,
        assets: vec![ManifestAsset {
            asset: "a1".into(),
            kind: fin_core::AssetKind::Media,
            fingerprint: "fp".into(),
            input: InputName::asset("a1").unwrap(),
            proxies: Vec::new(),
        }],
        fonts: ManifestFonts::default(),
        pcm: Default::default(),
    };
    let b = binding([(InputName::asset("a1").unwrap(), bound_file(path))]);
    write_manifest(&job, &m, &b);
    job
}

fn params(codec: ProxyCodec) -> ProxyParams {
    let (tier, audio, class) = (ProxyTier::Scrub, ProxySourceAudio::None, av1_decoder().1);
    ProxyParams {
        fingerprint: "fp".into(),
        tier,
        codec,
        decoder_class: class,
        audio,
        key: proxy_key("fp", tier, codec, class, audio).to_string(),
        asset: Some("a1".into()),
        file: None,
        project_id: None,
        branch: None,
        display: None,
        intra_ok: false,
    }
}

/// The job's run and its wall time in seconds, from `start` to its end.
fn run(job: &Job, codec: ProxyCodec) -> (Run, f64) {
    let mut env = worker_env();
    env.push(("FIN_TEST_STAGE_TIMES", "1".into()));
    let mut w = spawn_with(&["media"], &env);
    w.hello();
    let p = serde_json::to_value(params(codec)).unwrap();
    let mut start = job.start("media.proxy", p, &["in/manifest.json", "out/"]);
    start.diagnostics = true;
    let started = Instant::now();
    w.send(&HostMsg::Start(start));
    let run = w.drive(no_calls);
    (run, started.elapsed().as_secs_f64())
}

/// The item's result, or its error code.
fn outcome(run: &Run) -> Result<ProxyResult, String> {
    assert!(matches!(run.end, End::Result(_)), "{:?}", run.end);
    for e in &run.events {
        match e {
            Ev::Item(_, Some(v)) => return Ok(serde_json::from_value(v.clone()).unwrap()),
            Ev::ItemFailed(_, code) => return Err(code.clone()),
            _ => {}
        }
    }
    panic!("no outcome: {:?}", run.events)
}

/// `(phase, backend, micros)` of every sample the worker kept.
fn samples(job: &Job) -> Vec<(String, String, u64)> {
    let text = std::fs::read_to_string(job.out().join("stage-times.tsv")).unwrap();
    text.lines()
        .map(|l| {
            let mut f = l.split('\t');
            let (p, b, m) = (f.next().unwrap(), f.next().unwrap(), f.next().unwrap());
            (p.to_owned(), b.to_owned(), m.parse().unwrap())
        })
        .collect()
}

/// One table line per stage and backend: samples, total s, mean and p95 ms.
fn stage_rows(out: &mut String, samples: &[(String, String, u64)]) {
    for stage in STAGES {
        let mut backends: Vec<&str> = samples
            .iter()
            .filter(|s| s.0 == stage)
            .map(|s| s.1.as_str())
            .collect();
        backends.sort_unstable();
        backends.dedup();
        if backends.is_empty() {
            let _ = writeln!(out, "  {stage:<9} {:<12} {:>5}", "-", 0);
        }
        for backend in backends {
            let mut us: Vec<u64> = samples
                .iter()
                .filter(|s| s.0 == stage && s.1 == backend)
                .map(|s| s.2)
                .collect();
            us.sort_unstable();
            let total: u64 = us.iter().sum();
            let p95 = us[(us.len() * 95).div_ceil(100).saturating_sub(1)];
            let _ = writeln!(
                out,
                "  {stage:<9} {backend:<12} {:>5} {:>8.2} {:>8.2} {:>8.2}",
                us.len(),
                total as f64 / 1e6,
                total as f64 / us.len() as f64 / 1e3,
                p95 as f64 / 1e3,
            );
        }
    }
}

#[test]
#[ignore]
fn proxy_540_stage_timings() {
    if !gpu_or_skip("proxy_540_stage_timings") {
        return;
    }
    let n = frames();
    let (_dir, path) = clip(n);
    let gpu = fin_compositor::Gpu::from_env(false).unwrap().info();
    let mut out = format!(
        "media.proxy 540 bench: 1920x1080p{RATE} AV1 pattern, {n} frames, GPU {} ({}), {} {}\n",
        gpu.backend,
        std::env::var("FIN_GPU").unwrap_or_else(|_| "default".into()),
        std::env::consts::OS,
        std::env::consts::ARCH,
    );
    let _ = writeln!(
        out,
        "  {:<9} {:<12} {:>5} {:>8} {:>8} {:>8}",
        "stage", "backend", "n", "total_s", "mean_ms", "p95_ms"
    );
    for codec in [ProxyCodec::Av1, ProxyCodec::H264] {
        let job = job_for(&path);
        let (run, wall) = run(&job, codec);
        let r = match outcome(&run) {
            Ok(r) => r,
            Err(code) => {
                let _ = writeln!(out, "{}: skipped ({code})", codec.name());
                continue;
            }
        };
        let rt = r.frames as f64 / RATE as f64 / wall;
        let _ = writeln!(
            out,
            "{} via {} (decoder {}): wall {wall:.2} s, {rt:.2}x real time",
            codec.name(),
            r.backend,
            r.decoder,
        );
        let samples = samples(&job);
        stage_rows(&mut out, &samples);
        if !samples.iter().any(|s| s.0 == "readback" && s.2 > 0) {
            out.push_str("  (no readback: the scale ran on the CPU path, a software adapter)\n");
        }
    }
    println!("{out}");
}

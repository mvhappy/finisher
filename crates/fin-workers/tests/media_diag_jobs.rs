//! The cold `media` kinds' diagnostics (6B-1 plan Task 19): `media.proxy`, `media.thumbs` and
//! `media.probeDeep` put `job.done`'s `media` object in their result with `start.diagnostics` on
//! (and nothing with it off), and their stage timings go out as `render.stats`, the proxy's
//! encoder in `encode` rows and its GPU scale's NV12 readback in `readback` rows (a CPU scale's
//! composite is `cpu`, with no readback). Every payload decodes as its registered kind and
//! holds no path.
//! The proxy and thumbnail runs need a GPU adapter (`FIN_GPU`; skipped with a notice without one,
//! failed with `FIN_REQUIRE_GPU=1`).
// Tests build fixtures and read outputs by path (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

use crate::media_support;
use crate::support;

use std::path::{Path, PathBuf};

use fin_codecs::fixture::{ClipSpec, pattern_clip};
use fin_core::Rational;
use fin_core::events::payloads::{CopyPath, JobMedia, ResolutionBucket};
use fin_core::events::{decode_payload, kind};
use fin_jobs::HostMsg;
use fin_media::Size;
use fin_media::jobs::{
    InputName, MANIFEST_VERSION, ManifestAsset, ManifestFonts, ProbeDeepParams, ProxyCodec,
    ProxyParams, ProxySourceAudio, ProxyTier, RenderManifest, ThumbsMode, ThumbsParams, proxy_key,
    thumbs_key,
};
use media_support::{av1_decoder, gpu_or_skip, worker_env};
use serde_json::Value;
use support::{End, Job, Proc, Run, binding, bound_file, no_calls, spawn_with, write_manifest};

struct Clip {
    _dir: tempfile::TempDir,
    path: PathBuf,
}

fn clip(frames: u32, size: Size) -> Clip {
    let dir = tempfile::tempdir().unwrap();
    let path = std::fs::canonicalize(dir.path()).unwrap().join("clip.mp4");
    let spec = ClipSpec {
        frames,
        size,
        keyint: 10,
        ..ClipSpec::default()
    };
    std::fs::write(&path, pattern_clip(&spec).unwrap()).unwrap();
    Clip { _dir: dir, path }
}

/// A job whose manifest names asset `a1` (fingerprint `fp`) at `path`.
fn job_for(path: &Path) -> Job {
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
    write_manifest(
        &job,
        &m,
        &binding([(InputName::asset("a1").unwrap(), bound_file(path))]),
    );
    job
}

fn run(job: &Job, kind: &str, params: Value, grants: &[&str], diagnostics: bool) -> Run {
    let mut w: Proc = spawn_with(&["media"], &worker_env());
    w.hello();
    let mut start = job.start(kind, params, grants);
    start.diagnostics = diagnostics;
    w.send(&HostMsg::Start(start));
    w.drive(no_calls)
}

fn proxy(job: &Job, diagnostics: bool) -> Run {
    let tier = ProxyTier::Scrub;
    let p = ProxyParams {
        fingerprint: "fp".into(),
        tier,
        codec: ProxyCodec::Av1,
        decoder_class: av1_decoder().1,
        audio: ProxySourceAudio::None,
        key: proxy_key(
            "fp",
            tier,
            ProxyCodec::Av1,
            av1_decoder().1,
            ProxySourceAudio::None,
        )
        .to_string(),
        asset: Some("a1".into()),
        file: None,
        project_id: None,
        branch: None,
        display: None,
        intra_ok: false,
    };
    let params = serde_json::to_value(p).unwrap();
    run(
        job,
        "media.proxy",
        params,
        &["in/manifest.json", "out/"],
        diagnostics,
    )
}

/// The result's `media` object, decoded as `job.done`'s.
fn media_of(run: &Run) -> Option<JobMedia> {
    assert!(matches!(run.end, End::Result(_)), "{:?}", run.end);
    run.result()
        .get("media")
        .map(|m| serde_json::from_value(m.clone()).unwrap())
}

/// `(phase, backend, count)` of every `render.stats` sent; each decodes as the kind.
fn stats(run: &Run) -> Vec<(String, String, u64)> {
    let spec = kind("render.stats", 1).unwrap();
    run.diags("render.stats")
        .into_iter()
        .map(|s| {
            decode_payload(spec, s).unwrap_or_else(|e| panic!("{e}: {s}"));
            (
                s["phase"].as_str().unwrap().to_owned(),
                s["backend"].as_str().unwrap().to_owned(),
                s["histogram"]["count"].as_u64().unwrap(),
            )
        })
        .collect()
}

fn count(stats: &[(String, String, u64)], phase: &str, backend: &str) -> u64 {
    stats
        .iter()
        .filter(|(p, b, _)| p == phase && b == backend)
        .map(|(_, _, n)| n)
        .sum()
}

/// Nothing the worker sent names the clip's directory.
fn no_path(run: &Run, clip: &Clip) {
    let dir = clip.path.parent().unwrap().to_str().unwrap();
    let mut sent = run
        .result()
        .get("media")
        .map_or(String::new(), Value::to_string);
    for e in &run.events {
        if let support::Ev::Diag(_, v) = e {
            sent.push_str(&v.to_string());
        }
    }
    assert!(!sent.contains(dir) && !sent.contains("clip.mp4"), "{sent}");
}

#[test]
fn a_proxy_reports_its_media_object_and_encode_stats() {
    if !gpu_or_skip("a_proxy_reports_its_media_object_and_encode_stats") {
        return;
    }
    let c = clip(12, Size::new(1280, 720));
    let run = proxy(&job_for(&c.path), true);
    let m = media_of(&run).expect("a media object with diagnostics on");
    assert_eq!(
        (m.codec.as_str(), m.backend.as_str()),
        ("av1", av1_decoder().0)
    );
    assert_eq!(m.hw, av1_decoder().2);
    assert!(!m.cache_hit);
    assert_eq!(m.frames, 12);
    // 1280×720 into 960×540.
    assert_eq!(m.resolution, ResolutionBucket::Sd);
    assert_eq!(m.copy_path, CopyPath::Copy);
    assert!(m.rt_factor_milli > 0, "{m:?}");
    // The encoder that made the proxy (owner answer 6, 2026-11-14).
    let e = m.encoder.expect("a proxy names its encoder");
    assert_eq!(
        (e.codec.as_str(), e.backend.as_str(), e.hw),
        ("av1", "svt-av1", false)
    );
    let s = stats(&run);
    assert_eq!(count(&s, "decode", av1_decoder().0), 12, "{s:?}");
    // One row per frame and one for the end of the stream, per encoder backend.
    assert_eq!(count(&s, "encode", "svt-av1"), 13, "{s:?}");
    // 1280×720 → 960×540 is not 2:1, so the scale runs on the GPU and each frame's NV12
    // readback is its own row (#113), on the scale's GPU API.
    let api = s
        .iter()
        .find(|(p, _, _)| p == "composite")
        .expect("composite rows");
    assert_ne!(api.1, "cpu", "{s:?}");
    assert_eq!(count(&s, "composite", &api.1), 12, "{s:?}");
    assert_eq!(count(&s, "readback", &api.1), 12, "{s:?}");
    no_path(&run, &c);
}

#[test]
fn a_proxy_on_the_cpu_scale_labels_composite_cpu_and_reads_nothing_back() {
    if !gpu_or_skip("a_proxy_on_the_cpu_scale_labels_composite_cpu_and_reads_nothing_back") {
        return;
    }
    // 1920×1080 → 960×540 is 2:1: a software adapter scales it on the CPU (`scale::cpu`).
    let software = fin_compositor::Gpu::from_env(false)
        .unwrap()
        .info()
        .software;
    let c = clip(4, Size::new(1920, 1080));
    let run = proxy(&job_for(&c.path), true);
    let s = stats(&run);
    let readbacks: u64 = s.iter().filter(|r| r.0 == "readback").map(|r| r.2).sum();
    if software {
        assert_eq!(count(&s, "composite", "cpu"), 4, "{s:?}");
        assert_eq!(readbacks, 0, "{s:?}");
    } else {
        assert_eq!(count(&s, "composite", "cpu"), 0, "{s:?}");
        assert_eq!(readbacks, 4, "{s:?}");
    }
}

#[test]
fn diagnostics_off_the_cold_kinds_send_and_build_nothing() {
    if !gpu_or_skip("diagnostics_off_the_cold_kinds_send_and_build_nothing") {
        return;
    }
    let c = clip(4, Size::new(320, 180));
    let job = job_for(&c.path);
    let quiet = |run: &Run| {
        assert!(media_of(run).is_none(), "{:?}", run.result());
        assert!(
            !run.events
                .iter()
                .any(|e| matches!(e, support::Ev::Diag(..)))
        );
    };
    quiet(&proxy(&job, false));
    let probe = serde_json::to_value(probe_params()).unwrap();
    quiet(&run(
        &job,
        "media.probeDeep",
        probe,
        &["in/manifest.json"],
        false,
    ));
}

fn probe_params() -> ProbeDeepParams {
    ProbeDeepParams {
        asset: "a1".into(),
        fingerprint: "fp".into(),
        project_id: None,
        branch: None,
        display: None,
        render_version: None,
        caps_digest: None,
    }
}

#[test]
fn a_deep_probe_reports_its_first_frame() {
    let c = clip(3, Size::new(1920, 1080));
    let params = serde_json::to_value(probe_params()).unwrap();
    let run = run(
        &job_for(&c.path),
        "media.probeDeep",
        params,
        &["in/manifest.json"],
        true,
    );
    let m = media_of(&run).expect("a media object");
    assert_eq!(
        (m.codec.as_str(), m.backend.as_str()),
        ("av1", av1_decoder().0)
    );
    assert_eq!((m.frames, m.resolution), (1, ResolutionBucket::Hd1080));
    assert_eq!(m.rt_factor_milli, 0);
    assert_eq!(count(&stats(&run), "decode", av1_decoder().0), 1);
    no_path(&run, &c);
}

#[test]
fn thumbnails_report_their_media_object() {
    if !gpu_or_skip("thumbnails_report_their_media_object") {
        return;
    }
    let c = clip(30, Size::new(640, 360));
    let mode = ThumbsMode::Thumbs {
        times: vec![Rational::from_int(0), Rational::new(1, 2).unwrap()],
        max_side: 160,
    };
    let p = ThumbsParams {
        fingerprint: "fp".into(),
        asset: "a1".into(),
        key: thumbs_key("fp", &mode, av1_decoder().1).to_string(),
        mode,
        decoder_class: av1_decoder().1,
        only: None,
        project_id: None,
        branch: None,
        display: None,
    };
    let params = serde_json::to_value(p).unwrap();
    let run = run(
        &job_for(&c.path),
        "media.thumbs",
        params,
        &["in/manifest.json", "out/"],
        true,
    );
    let m = media_of(&run).expect("a media object");
    assert_eq!(
        (m.codec.as_str(), m.backend.as_str()),
        ("av1", av1_decoder().0)
    );
    assert_eq!((m.frames, m.resolution), (2, ResolutionBucket::Sd));
    assert!(!m.cache_hit);
    let s = stats(&run);
    assert_eq!(count(&s, "decode", av1_decoder().0), 2, "{s:?}");
    assert!(s.iter().all(|(p, _, _)| p != "encode"), "{s:?}");
    no_path(&run, &c);
}

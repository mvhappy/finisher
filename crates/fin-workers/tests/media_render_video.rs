//! An export's video frames (6E plan Task 10, Decisions 7, 8, 10, 11, 14), through the
//! `test-hooks` probe kind `media.testRenderVideo`, which runs `render_video.rs`'s
//! `RenderFrames` over a range in a real `fin-workers media` process and, only when every frame
//! rendered, writes each NV12 frame to `out/frame-<n>.nv12` (Y then UV). The real kind
//! (`media.render`, Task 12) feeds the same frames to the encoder. GPU tests pick the adapter
//! with `FIN_GPU` and skip without one unless `FIN_REQUIRE_GPU=1`.
// Tests build fixtures and read outputs by path (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

use crate::media_support;
use crate::support;

use std::fs::File;

use fin_codecs::FrameReader;
use fin_codecs::fixture::ClipSpec;
use fin_container::Limits;
use fin_core::{ItemBody, Rational, Resolution};
use fin_jobs::HostMsg;
use fin_media::export::template;
use fin_media::jobs::{
    LookResult, LookSource, PlanSample, RenderParams, RenderPurpose, RenderRange,
};
use fin_media::testing::read_id_y;
use fin_media::{Size, frame_at};
use media_support::{Fixture, gpu_or_skip, make_proxy, plan_hash, r, worker_env};
use serde_json::json;
use support::{Job, Proc, Run, no_calls, spawn_with};

const PROBE: &str = "media.testRenderVideo";
/// The tests' timeline: the pattern clip's own size, so the clip fills it.
const SMALL: Resolution = Resolution {
    width: 320,
    height: 180,
};

/// The fixture at `SMALL`.
fn small(spec: ClipSpec) -> Fixture {
    let mut fx = Fixture::with_clip(spec);
    fx.project.timelines[0].resolution = SMALL;
    fx
}

/// A template at the timeline's size, or `fixed` (`[w, h]`).
fn template_json(fixed: Option<[u32; 2]>) -> fin_media::export::FormatTemplate {
    let size = match fixed {
        Some([w, h]) => json!({ "fixed": { "width": w, "height": h } }),
        None => json!("timeline"),
    };
    let t = json!({
        "name": "test-frames",
        "version": 1,
        "title": "Frames",
        "container": "mp4",
        "video": {
            "codec": "av1",
            "profile": "main",
            "size": size,
            "rc": { "vbr": { "bps": 2000000 } },
            "gop": { "secondsMilli": 2000, "closed": true },
            "preset": 8
        },
        "audio": { "codec": "opus", "bitrate": 160000, "channels": 2, "rate": 48000 },
        "loudness": null
    });
    template::parse(&t.to_string()).unwrap()
}

/// The frame times of `[from, to)` at 30 fps.
fn times(from: Rational, to: Rational) -> Vec<Rational> {
    let mut out = Vec::new();
    let mut n = 0i64;
    loop {
        let t = from.checked_add(Rational::new(n, 30).unwrap()).unwrap();
        if t >= to {
            return out;
        }
        out.push(t);
        n += 1;
    }
}

/// `media.render` params for `[from, to)` with the samples the host sends: those of
/// `RenderRange::sample_frames` (ranges here are under 10 s: frames `0` and `N − 1`).
fn params(fx: &Fixture, from: Rational, to: Rational, fixed: Option<[u32; 2]>) -> RenderParams {
    let range = RenderRange::of(from, to, Rational::from_int(30), to).unwrap();
    let at: Vec<Rational> = range
        .sample_frames()
        .into_iter()
        .map(|n| range.frame_time(n).unwrap())
        .collect();
    assert_eq!(at.first(), times(from, to).first(), "frame 0's time");
    RenderParams {
        project_id: "p1".into(),
        branch: "main".into(),
        rev: 1,
        facts_digest: "0".repeat(64),
        timeline: "tl1".into(),
        from,
        to,
        template: template_json(fixed),
        pack: None,
        purpose: RenderPurpose::Export,
        out_name: "export.mp4".into(),
        out: None,
        overwrite: false,
        resolution: None,
        rate: None,
        confine: None,
        plan_samples: at
            .into_iter()
            .map(|t| PlanSample {
                at: t,
                blake3: plan_hash(&fx.plan(t)),
            })
            .collect(),
        qualified: vec![],
        software: None,
        audio_plan: None,
    }
}

fn worker() -> Proc {
    let mut p = spawn_with(&["media"], &worker_env());
    p.hello();
    p
}

fn probe(p: &mut Proc, job: &Job, params: &RenderParams, check_manifest: bool) -> Run {
    let start = job.start(
        PROBE,
        json!({ "render": params, "checkManifest": check_manifest }),
        &["in/snapshot.json", "in/manifest.json", "out/"],
    );
    p.send(&HostMsg::Start(start));
    p.drive(no_calls)
}

fn run(job: &Job, params: &RenderParams) -> Run {
    probe(&mut worker(), job, params, true)
}

/// The NV12 frames the probe wrote, in order.
fn frames(job: &Job, n: u64, size: Size) -> Vec<(Vec<u8>, Vec<u8>)> {
    let luma = (size.width * size.height) as usize;
    (0..n)
        .map(|i| {
            let mut b = std::fs::read(job.out().join(format!("frame-{i}.nv12"))).unwrap();
            assert_eq!(b.len(), luma + luma / 2, "frame {i}'s planes");
            let uv = b.split_off(luma);
            (b, uv)
        })
        .collect()
}

fn out_is_empty(job: &Job) -> bool {
    std::fs::read_dir(job.out()).unwrap().next().is_none()
}

#[test]
fn render_never_reads_a_proxy() {
    if !gpu_or_skip("render_never_reads_a_proxy") {
        return;
    }
    let fx = small(ClipSpec::default());
    let proxy = make_proxy(&fx);
    let manifest = fx.manifest_with(&proxy);
    // The control: the proxy is a verified `1080` entry a look reads.
    let job = fx.job(Some(&manifest));
    let mut look = fx.params(&[r("1/2")]);
    look.size = Some(Size::new(320, 180));
    let start = job.start(
        "media.look",
        serde_json::to_value(&look).unwrap(),
        &["in/snapshot.json", "in/manifest.json", "out/"],
    );
    let mut p = worker();
    p.send(&HostMsg::Start(start));
    let res: LookResult = serde_json::from_value(p.drive(no_calls).result().clone()).unwrap();
    assert_eq!(
        res.frames[0].source,
        LookSource::Proxy,
        "the control reads the proxy"
    );

    // The job: a render manifest listing a proxy is refused before any frame.
    let params = params(&fx, r("0"), r("1"), None);
    let job = fx.job(Some(&manifest));
    let e = run(&job, &params).error().clone();
    assert_eq!(e.code, "PLAN_MISMATCH", "{e:?}");
    assert_eq!(e.details["reason"], "proxyInRender");
    assert_eq!(e.details["assets"], json!([fx.av1_id]));
    assert!(out_is_empty(&job));

    // The provider under the job (the manifest check skipped): frames come from the original,
    // and the proxy is never opened (a try counts as `proxied` or records a fallback). This
    // half passes without `SourceMode` too (a provider's `reads` defaults to originals);
    // `sources.rs`' `render_mode_never_reads_a_proxy_whatever_reads_says` is the test that
    // fails without it (a render provider told `ProxyFirst`).
    let job = fx.job(Some(&manifest));
    let run = probe(&mut worker(), &job, &params, false);
    let v = run.result();
    assert_eq!(
        (v["proxied"].as_u64(), v["fallbacks"].as_u64()),
        (Some(0), Some(0)),
        "{v}"
    );
    let size = Size::new(320, 180);
    for (n, (y, _)) in frames(&job, 30, size).iter().enumerate() {
        let t = Rational::new(n as i64, 30).unwrap();
        assert_eq!(
            read_id_y(y, size.width, size.height),
            Some(fx.expected_frame(t)),
            "frame {n}"
        );
    }
}

#[test]
fn missing_original_fails_not_skips() {
    if !gpu_or_skip("missing_original_fails_not_skips") {
        return;
    }
    let fx = small(ClipSpec::default());
    let params = params(&fx, r("0"), r("1"), None);
    // `null` in the manifest.
    let mut manifest = fx.manifest();
    manifest.assets.retain(|a| a.asset != fx.h264_id);
    fx.bind(
        fin_media::jobs::InputName::asset(&fx.av1_id).unwrap(),
        fin_media::jobs::Bound::absent(None),
    );
    let job = fx.job(Some(&manifest));
    let e = run(&job, &params).error().clone();
    assert_eq!(e.code, "ORIGINALS_MISSING", "{e:?}");
    assert_eq!(
        e.details["assets"],
        json!([{ "asset": fx.av1_id, "reason": "missing" }])
    );
    assert_eq!(
        (&e.details["asset"], &e.details["reason"]),
        (&json!(fx.av1_id), &json!("missing"))
    );
    assert_eq!(e.details["items"][0]["item"], "c1");
    assert_eq!(e.details["frame"], 0);
    assert!(out_is_empty(&job), "nothing in out/");
    // Not in the manifest at all: a bug in `references`, never a silent skip.
    let mut manifest = fx.manifest();
    manifest.assets.retain(|a| a.asset != fx.av1_id);
    let job = fx.job(Some(&manifest));
    let e = run(&job, &params).error().clone();
    assert_eq!(e.code, "ORIGINALS_MISSING");
    assert_eq!(e.details["assets"][0]["reason"], "notInManifest");
    // Gone from its path after the manifest was made.
    fx.bind(
        fin_media::jobs::InputName::asset(&fx.av1_id).unwrap(),
        support::bound_file(&fx.av1),
    );
    let job = fx.job(None);
    std::fs::remove_file(&fx.av1).unwrap();
    let e = run(&job, &params).error().clone();
    assert_eq!(e.code, "ORIGINALS_MISSING", "{e:?}");
    assert_eq!(e.details["assets"][0]["reason"], "notFound");
    assert!(out_is_empty(&job));
}

#[test]
fn frame_n_at_rational_time() {
    if !gpu_or_skip("frame_n_at_rational_time") {
        return;
    }
    let fx = small(ClipSpec {
        vfr: true,
        ..ClipSpec::default()
    });
    let (from, to) = (r("1/3"), r("2"));
    let params = params(&fx, from, to, None);
    let job = fx.job(None);
    let v = run(&job, &params).result().clone();
    assert_eq!(v["frames"], 50, "⌈(2 − 1/3) × 30⌉");
    let reader = FrameReader::open(
        File::open(&fx.av1).unwrap(),
        &Limits::default(),
        &fin_codecs::ProbeResult::software_only(),
    )
    .unwrap();
    let table = reader.table();
    let size = Size::new(320, 180);
    let mut ties = 0;
    for (n, (y, _)) in frames(&job, 50, size).iter().enumerate() {
        let t = from
            .checked_add(Rational::new(n as i64, 30).unwrap())
            .unwrap();
        let want = fx.expected_frame(t);
        assert_eq!(
            read_id_y(y, size.width, size.height),
            Some(want),
            "frame {n} at {t}"
        );
        // A source time exactly between two presented frames goes to the earlier one.
        let s = fx.plan(t).layers[0].source.as_ref().unwrap().time;
        let i = frame_at(table, s).index;
        if i + 1 < table.frames().len() {
            let mid = table
                .pts_seconds(i)
                .checked_add(table.pts_seconds(i + 1))
                .unwrap()
                .checked_div(Rational::from_int(2))
                .unwrap();
            if mid == s {
                ties += 1;
                assert_eq!(want as usize, i, "the tie at {t} goes to the earlier frame");
            }
        }
    }
    assert!(
        ties > 0,
        "the VFR clip's 2- and 3-frame durations put a midpoint on the grid"
    );
}

#[test]
fn plan_sample_mismatch_fails() {
    if !gpu_or_skip("plan_sample_mismatch_fails") {
        return;
    }
    let fx = small(ClipSpec::default());
    let good = params(&fx, r("0"), r("1"), None);
    let refused = |p: &RenderParams| {
        let job = fx.job(None);
        let e = run(&job, p).error().clone();
        assert_eq!(e.code, "PLAN_MISMATCH", "{e:?}");
        assert!(out_is_empty(&job));
        e
    };
    let mut wrong = good.clone();
    wrong.plan_samples[1].blake3 = "f".repeat(64);
    let e = refused(&wrong);
    assert_eq!(
        (e.details["reason"].as_str(), e.details["frame"].as_u64()),
        (Some("hash"), Some(29))
    );
    // The last frame's sample left out.
    let mut short = good.clone();
    short.plan_samples.pop();
    assert_eq!(refused(&short).details["reason"], "noSample");
    // A sample at a time no sampled frame is at (`samples_are_exactly_the_contract` in
    // `render_video.rs` covers missing 10 s samples and duplicates without a GPU).
    let mut off = good.clone();
    off.plan_samples.push(PlanSample {
        at: r("1/60"),
        blake3: plan_hash(&fx.plan(r("1/60"))),
    });
    let e = refused(&off);
    assert_eq!(
        (e.details["reason"].as_str(), &e.details["at"]),
        (Some("extraSample"), &json!(r("1/60")))
    );
    // A second sample on frame 0.
    let mut twice = good.clone();
    twice.plan_samples.push(good.plan_samples[0].clone());
    assert_eq!(refused(&twice).details["reason"], "extraSample");
    // The good samples pass.
    let job = fx.job(None);
    assert_eq!(run(&job, &good).result()["frames"], 30);
}

#[test]
fn skip_refuses_by_severity() {
    if !gpu_or_skip("skip_refuses_by_severity") {
        return;
    }
    // A layer the provider cannot draw (an image layer whose file is a video: `images.rs`
    // refuses it since the export draws through `Pictures`, 6E Task 19): refused, with its items.
    let mut fx = small(ClipSpec::default());
    let h264 = fx.h264_id.clone();
    let items = &mut fx.project.timelines[0].tracks[0].items;
    items.iter_mut().find(|i| i.id == "c2").unwrap().body = ItemBody::Image { asset: h264 };
    let p = params(&fx, r("1"), r("3"), None);
    let job = fx.job(None);
    let e = run(&job, &p).error().clone();
    assert_eq!(e.code, "UNSUPPORTED_CONTAINER", "{e:?}");
    assert_eq!(e.details["items"][0]["item"], "c2");
    assert_eq!(e.details["items"][0]["code"], "UNSUPPORTED_CONTAINER");
    assert_eq!(e.details["frame"], 30, "the first frame at 2 s");
    assert!(out_is_empty(&job));
    // A clip whose source cannot be decoded refuses too (a look skips it): the H.264 stub is
    // `CODEC_UNAVAILABLE` where nothing decodes H.264 (Linux), and `MEDIA_CORRUPT` (its `avcC`
    // is a stub) where Media Foundation (Windows, 6B-1 Task 8) or VideoToolbox (macOS, 6B-1
    // Task 4) does.
    let fx = small(ClipSpec::default());
    let p = params(&fx, r("1"), r("3"), None);
    let job = fx.job(None);
    let e = run(&job, &p).error().clone();
    // Spec §17's top-level shape, then where and what.
    assert_eq!(e.details["asset"], json!(fx.h264_id), "{e:?}");
    let platform = if cfg!(windows) {
        Some("mf-ms")
    } else if cfg!(target_os = "macos") {
        Some("videotoolbox")
    } else {
        None
    };
    if let (Some(backend), "MEDIA_CORRUPT") = (platform, e.code.as_str()) {
        assert_eq!(
            (&e.details["backend"], &e.details["box"]),
            (&json!(backend), &json!("avcC"))
        );
    } else {
        assert_eq!(e.code, "CODEC_UNAVAILABLE", "{e:?}");
        assert_eq!(e.details["codec"], "h264");
        assert_eq!(e.details["direction"], "decode");
    }
    assert_eq!(
        (&e.details["frame"], &e.details["items"][0]["item"]),
        (&json!(30), &json!("c2"))
    );
    // A source time past its original's last frame only warns: the last frame is drawn.
    let mut fx = small(ClipSpec::default());
    let tl = &mut fx.project.timelines[0];
    tl.tracks[0].items.retain(|i| i.id != "c2");
    tl.tracks[0].items[0].duration = r("3");
    let av1 = fx.av1_id.clone();
    fx.project.assets.get_mut(&av1).unwrap().duration = Some(r("3"));
    let p = params(&fx, r("2"), r("3"), None);
    let job = fx.job(None);
    let v = run(&job, &p).result().clone();
    assert_eq!(v["frames"], 30);
    let warnings = v["warnings"].as_array().unwrap();
    assert_eq!(
        warnings.len(),
        1,
        "one warning per item and code: {warnings:?}"
    );
    assert_eq!(warnings[0]["code"], "SOURCE_OUT_OF_RANGE");
    assert_eq!(warnings[0]["details"]["item"], "c1");
    let size = Size::new(320, 180);
    let last = frames(&job, 30, size).pop().unwrap();
    assert_eq!(read_id_y(&last.0, size.width, size.height), Some(63));
}

#[test]
fn render_digest_stable() {
    if !gpu_or_skip("render_digest_stable") {
        return;
    }
    let fx = small(ClipSpec::default());
    let params = params(&fx, r("0"), r("2"), None);
    let digest = |job: &Job, run: &Run| -> String {
        let v = run.result();
        // The digest is BLAKE3 over the NV12 planes in frame order.
        let mut h = blake3::Hasher::new();
        for (y, uv) in frames(job, 60, Size::new(320, 180)) {
            h.update(&y);
            h.update(&uv);
        }
        assert_eq!(v["digest"], json!(h.finalize().to_hex().to_string()));
        v["digest"].as_str().unwrap().to_owned()
    };
    let (a, b) = (fx.job(None), fx.job(None));
    let first = digest(&a, &run(&a, &params));
    let second = digest(&b, &run(&b, &params));
    assert_eq!(first, second, "two fresh workers");
    // A restart (an encoder `Restart`) after 10 frames starts the digest over: the same.
    let c = fx.job(None);
    let start = c.start(
        PROBE,
        json!({ "render": params, "restartAfter": 10 }),
        &["in/snapshot.json", "in/manifest.json", "out/"],
    );
    let mut p = worker();
    p.send(&HostMsg::Start(start));
    assert_eq!(digest(&c, &p.drive(no_calls)), first, "after a restart");
    // A warm worker's second job (device and sources reused) hands on the same frames.
    let mut p = spawn_with(&["media", "--warm"], &worker_env());
    p.hello();
    for _ in 0..2 {
        let c = fx.job(None);
        let run = probe(&mut p, &c, &params, true);
        assert_eq!(digest(&c, &run), first, "a warm worker");
    }
}

#[test]
fn the_frame_fit_letterboxes_and_warns() {
    if !gpu_or_skip("the_frame_fit_letterboxes_and_warns") {
        return;
    }
    let fx = small(ClipSpec::default());
    // A 16:9 timeline in a 9:16 frame: bars above and below.
    let p = params(&fx, r("0"), r("1/3"), Some([180, 320]));
    let job = fx.job(None);
    let v = run(&job, &p).result().clone();
    assert_eq!(v["frameSize"], json!({ "width": 180, "height": 320 }));
    let vp = &v["viewport"];
    assert_eq!(
        (&vp["x"], &vp["y"], &vp["width"], &vp["height"]),
        (&json!(0), &json!(108), &json!(180), &json!(102))
    );
    let w = v["warnings"].as_array().unwrap();
    assert_eq!(w[0]["code"], "EXPORT_ASPECT_FIT", "{w:?}");
    assert_eq!(
        w[0]["details"],
        json!({
            "timeline": [320, 180],
            "frame": [180, 320],
            "template": "test-frames",
            "viewport": { "x": 0, "y": 108, "width": 180, "height": 102 },
        })
    );
    for (y, uv) in frames(&job, 10, Size::new(180, 320)) {
        assert!(y[..180 * 108].iter().all(|&c| c == 16), "the top bar");
        assert!(y[180 * 210..].iter().all(|&c| c == 16), "the bottom bar");
        assert!(
            uv[..180 * 54].iter().all(|&c| c == 128),
            "the top bar's chroma"
        );
        assert!(
            y[180 * 108..180 * 210].iter().any(|&c| c != 16),
            "the picture"
        );
    }
    // The timeline's own aspect: no bars, no warning.
    let p = params(&fx, r("0"), r("1/3"), None);
    let job = fx.job(None);
    let v = run(&job, &p).result().clone();
    assert_eq!(v["warnings"], json!([]));
}

/// An export opens decoders from what the capability report kept (6B-1 Task 8 review round 2,
/// `start.job.extra.avoid`), like every media job: a test-hooks worker with a VideoToolbox-named
/// AV1 decoder first that fails every packet (`FIN_TEST_FAKE_DECODER`, as `media_avoid.rs`)
/// renders the range with dav1d when told to avoid it.
#[test]
fn render_opens_no_avoided_decoder() {
    if !gpu_or_skip("render_opens_no_avoided_decoder") {
        return;
    }
    let fx = small(ClipSpec::default());
    let (from, to) = (r("0"), r("1/3"));
    let params = params(&fx, from, to, None);
    let mut env = worker_env();
    env.push(("FIN_TEST_FAKE_DECODER", "videotoolbox:av1".to_string()));
    let render = |avoid: bool| {
        let job = fx.job(None);
        let mut start = job.start(
            PROBE,
            json!({ "render": &params, "checkManifest": true }),
            &["in/snapshot.json", "in/manifest.json", "out/"],
        );
        if avoid {
            start.job.extra = Some(json!({
                "avoid": { "decoders": [{ "backend": "videotoolbox", "codec": "av1" }] }
            }));
        }
        let mut p = spawn_with(&["media"], &env);
        p.hello();
        p.send(&HostMsg::Start(start));
        (job, p.drive(no_calls))
    };
    // Without the avoid set the fake opens first and the render fails.
    let (job, run) = render(false);
    let e = run.error();
    assert!(!e.code.is_empty(), "{e:?}");
    assert!(out_is_empty(&job));
    // Told to avoid it, dav1d decodes every frame.
    let (job, run) = render(true);
    assert_eq!(run.result()["frames"], 10);
    let size = Size::new(320, 180);
    for (n, (y, _)) in frames(&job, 10, size).iter().enumerate() {
        let t = Rational::new(n as i64, 30).unwrap();
        assert_eq!(
            read_id_y(y, size.width, size.height),
            Some(fx.expected_frame(t)),
            "frame {n}"
        );
    }
}

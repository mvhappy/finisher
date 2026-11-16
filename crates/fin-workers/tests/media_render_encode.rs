//! The export's encode pipeline in a real `fin-workers media` process (6E plan Task 11,
//! Decision 13): the `test-hooks` probe `media.testRenderVideo` with `encode: true` renders a
//! range from the originals on the GPU (Task 10's `RenderFrames`) and hands each frame to the
//! two-thread pipeline, which encodes it with the worker's own encoder (SVT-AV1 here) into
//! `out/export.mp4` with `moov` first. The kind itself (`media.render`, audio and verification)
//! is Task 12's; the pipeline's failure modes are `src/media/render_encode_test.rs`'. GPU tests
//! pick the adapter with `FIN_GPU` and skip without one unless `FIN_REQUIRE_GPU=1`.
// Tests build fixtures and read outputs by path (`scripts/clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

mod media_support;
mod support;

use std::fs::File;

use fin_codecs::FrameReader;
use fin_codecs::fixture::ClipSpec;
use fin_container::{Demuxer, Limits};
use fin_core::{Rational, Resolution};
use fin_jobs::HostMsg;
use fin_media::export::template;
use fin_media::jobs::{PlanSample, RenderParams, RenderPurpose, RenderRange};
use fin_media::testing::read_id_y;
use fin_media::{Matrix, Primaries, Range, Transfer, VideoCodec};
use media_support::{Fixture, gpu_or_skip, plan_hash, r, worker_env};
use serde_json::json;
use support::{Job, no_calls, spawn_with};

const PROBE: &str = "media.testRenderVideo";

/// An AV1 template at the timeline's size, no loudness.
fn template() -> fin_media::export::FormatTemplate {
    let t = json!({
        "name": "test-encode",
        "version": 1,
        "title": "Encode",
        "container": "mp4",
        "video": {
            "codec": "av1",
            "profile": "main",
            "size": "timeline",
            "rc": { "vbr": { "bps": 2000000 } },
            "gop": { "secondsMilli": 1000, "closed": true },
            "preset": 10
        },
        "audio": { "codec": "opus", "bitrate": 160000, "channels": 2, "rate": 48000 },
        "loudness": null
    });
    template::parse(&t.to_string()).unwrap()
}

fn params(fx: &Fixture, from: Rational, to: Rational) -> RenderParams {
    let range = RenderRange::of(from, to, Rational::from_int(30), to).unwrap();
    RenderParams {
        project_id: "p1".into(),
        branch: "main".into(),
        rev: 1,
        facts_digest: "0".repeat(64),
        timeline: "tl1".into(),
        from,
        to,
        template: template(),
        pack: None,
        purpose: RenderPurpose::Export,
        out_name: "export.mp4".into(),
        plan_samples: range
            .sample_frames()
            .into_iter()
            .map(|n| {
                let at = range.frame_time(n).unwrap();
                PlanSample {
                    at,
                    blake3: plan_hash(&fx.plan(at)),
                }
            })
            .collect(),
        audio_plan: None,
    }
}

fn encode(job: &Job, params: &RenderParams) -> support::Run {
    let mut p = spawn_with(&["media"], &worker_env());
    p.hello();
    let start = job.start(
        PROBE,
        json!({ "render": params, "encode": true }),
        &["in/snapshot.json", "in/manifest.json", "out/"],
    );
    p.send(&HostMsg::Start(start));
    p.drive(no_calls)
}

/// GPU frames through the encode thread into an MP4 whose every frame decodes to the source
/// frame the timeline shows at `from + n / rate`.
#[test]
fn export_frames_encoded_in_order() {
    if !gpu_or_skip("export_frames_encoded_in_order") {
        return;
    }
    let mut fx = Fixture::with_clip(ClipSpec::default());
    fx.project.timelines[0].resolution = Resolution {
        width: 320,
        height: 180,
    };
    let (from, to) = (r("1/3"), r("2"));
    let params = params(&fx, from, to);
    let job = fx.job(None);
    let run = encode(&job, &params);
    let v = run.result().clone();
    assert_eq!(v["frames"], 50, "⌈(2 − 1/3) × 30⌉");
    assert_eq!(v["encoder"], "svt-av1");
    assert_eq!(v["passes"], 1);
    assert_eq!(v["fellBack"], json!([]));
    assert!(v["maxInFlight"].as_u64().unwrap() <= 6);
    // Progress in the video phase, up to every frame.
    let done = run.progress();
    assert!(!done.is_empty());
    assert!(run.phases.iter().all(|p| p.as_deref() == Some("video")));
    assert_eq!(done.last(), Some(&50.0));
    assert!(done.windows(2).all(|w| w[1] >= w[0]));

    let path = job.out().join("export.mp4");
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(&bytes[4..8], b"ftyp");
    let d = Demuxer::open(File::open(&path).unwrap(), &Limits::default()).unwrap();
    let track = d.video().unwrap();
    assert_eq!(track.params.codec, VideoCodec::Av1);
    assert_eq!(track.table.len(), 50);
    let c = track.colour;
    assert_eq!(
        (c.primaries, c.transfer, c.matrix, c.range),
        (
            Primaries::Bt709,
            Transfer::Bt709,
            Matrix::Bt709,
            Range::Limited
        )
    );
    let mut reader = FrameReader::open(
        File::open(&path).unwrap(),
        &Limits::default(),
        &fin_codecs::ProbeResult::software_only(),
    )
    .unwrap();
    for n in 0..50 {
        let t = from
            .checked_add(Rational::new(n as i64, 30).unwrap())
            .unwrap();
        let f = reader.frame(n).unwrap();
        let p = &f.planes[0];
        let y: Vec<u8> = (0..p.height as usize)
            .flat_map(|row| p.data[row * p.stride..row * p.stride + p.width as usize].to_vec())
            .collect();
        assert_eq!(
            read_id_y(&y, p.width, p.height),
            Some(fx.expected_frame(t)),
            "frame {n} at {t}"
        );
    }
}

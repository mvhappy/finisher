//! The backends a media job must not open (plan 6B-1 Task 8 review round 2): the host hands
//! every job the capability report's dropped decoders and excluded encoders as
//! `start.job.extra.avoid`, and the worker opens from the rest. A test-hooks worker started
//! with `FIN_TEST_FAKE_DECODER=videotoolbox:av1` has a VideoToolbox-named AV1 decoder first that
//! opens but fails every packet, on any machine (deterministic: no Mac or AV1 hardware needed);
//! the report would have dropped it, and a job told to avoid it decodes with dav1d.
// Tests build fixtures and read outputs by path (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

use crate::media_support;
use crate::support;

use fin_jobs::HostMsg;
use fin_media::jobs::{LookResult, ProbeDeepParams, ProbeDeepResult};
use media_support::{Fixture, gpu_or_skip, r, worker_env};
use serde_json::{Value, json};
use support::{Job, Proc, Run, no_calls, spawn_with};

const FAKE: (&str, &str) = ("FIN_TEST_FAKE_DECODER", "videotoolbox:av1");

fn avoid_vt() -> Value {
    json!({ "avoid": { "decoders": [{ "backend": "videotoolbox", "codec": "av1" }] } })
}

fn worker(warm: bool) -> Proc {
    let mut env = worker_env();
    env.push((FAKE.0, FAKE.1.to_string()));
    let args: &[&str] = if warm {
        &["media", "--warm"]
    } else {
        &["media"]
    };
    let mut p = spawn_with(args, &env);
    p.hello();
    p
}

fn probe_deep(fx: &Fixture, extra: Option<Value>) -> ProbeDeepResult {
    let p = ProbeDeepParams {
        asset: fx.av1_id.clone(),
        fingerprint: "fp-av1".into(),
        project_id: None,
        branch: None,
        display: None,
        render_version: None,
        caps_digest: None,
    };
    let job = fx.job(None);
    let mut start = job.start(
        "media.probeDeep",
        serde_json::to_value(&p).unwrap(),
        &["in/manifest.json"],
    );
    start.job.extra = extra;
    let mut w = worker(false);
    w.send(&HostMsg::Start(start));
    serde_json::from_value(w.drive(no_calls).result().clone()).unwrap()
}

#[test]
fn probe_deep_opens_no_avoided_decoder() {
    let fx = Fixture::new();
    // Without the report's avoid set the fake opens first and fails the frame.
    let r = probe_deep(&fx, None);
    assert!(!r.decodable, "{r:?}");
    assert_eq!(
        r.failure.as_ref().map(|f| f.code.as_str()),
        Some("DECODE_FAILED")
    );
    // Told to avoid it, the probe decodes with what the jobs use: this machine's first AV1
    // decoder but VideoToolbox (dav1d, or Media Foundation's on Windows).
    let r = probe_deep(&fx, Some(avoid_vt()));
    assert!(r.decodable, "{:?}", r.failure);
    assert_eq!(
        r.backend.as_deref(),
        Some(media_support::av1_decoder_avoiding(Some("videotoolbox")).0)
    );
}

#[test]
fn a_malformed_avoid_set_is_refused() {
    let fx = Fixture::new();
    let job = fx.job(None);
    let mut start = job.start("media.probeDeep", json!({}), &["in/manifest.json"]);
    start.job.extra = Some(json!({ "avoid": { "decoders": "all" } }));
    let mut w = worker(false);
    w.send(&HostMsg::Start(start));
    assert_eq!(w.drive(no_calls).error().code, "JOB_PARAMS_INVALID");
}

fn look(p: &mut Proc, job: &Job, fx: &Fixture, extra: Option<Value>) -> Run {
    let params = fx.params(&[r("1")]);
    let mut start = job.start(
        "media.look",
        serde_json::to_value(&params).unwrap(),
        &["in/snapshot.json", "in/manifest.json", "out/"],
    );
    start.diagnostics = true;
    start.job.extra = extra;
    p.send(&HostMsg::Start(start));
    p.drive(no_calls)
}

#[test]
fn look_opens_no_avoided_decoder_and_a_new_avoid_set_reopens_its_sources() {
    if !gpu_or_skip("look_opens_no_avoided_decoder") {
        return;
    }
    let fx = Fixture::new();
    // One warm worker: the first look opens the AV1 clip with the fake and leaves its layer out.
    let mut w = worker(true);
    let run = look(&mut w, &fx.job(None), &fx, None);
    let first: LookResult = serde_json::from_value(run.result().clone()).unwrap();
    assert!(!first.skipped.is_empty(), "the fake decoded: {first:?}");
    // The next look avoids it: the source opened with the fake is not reused, this machine's AV1
    // decoder but VideoToolbox draws it (the avoid set also drops a real VideoToolbox).
    let run = look(&mut w, &fx.job(None), &fx, Some(avoid_vt()));
    let next: LookResult = serde_json::from_value(run.result().clone()).unwrap();
    assert!(next.skipped.is_empty(), "{:?}", next.skipped);
    assert_eq!(next.stats.sources_reused, 0, "{:?}", next.stats);
    let media = next.stats.media.expect("diagnostics on");
    assert_eq!(
        media.backend.as_str(),
        media_support::av1_decoder_avoiding(Some("videotoolbox")).0
    );
}

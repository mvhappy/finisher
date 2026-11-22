//! `media.encoderQuality` (6E Task 30) driven over the envelope as `finisherd` drives it: the
//! check opens the capability probe's GPU before it probes (6E Batch J review, Windows dual
//! GPU), and a machine without a usable GPU still answers, as `media.capabilities` answers
//! `gpu: null`.
// Tests build fixtures by path (`scripts/clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

mod media_support;
mod support;

use fin_jobs::HostMsg;
use fin_media::jobs::{EncoderQualityResult, QUALITY_CHECK_VERSION};
use media_support::worker_env;
use serde_json::json;
use support::{Job, no_calls, spawn_with};

/// `FIN_GPU` naming no backend family: no GPU is opened and nothing is pinned, so the probe's
/// GPU is `None` (not the job's error) and the check runs on what the machine has.
#[test]
fn the_check_answers_without_a_gpu() {
    let mut env: Vec<_> = (worker_env().into_iter())
        .filter(|(k, _)| *k != "FIN_GPU" && *k != "FIN_GPU_ADAPTER")
        .collect();
    env.push(("FIN_GPU", "nope".into()));
    let mut p = spawn_with(&["media", "--warm"], &env);
    p.hello();
    let job = Job::new();
    p.send(&HostMsg::Start(job.start(
        "media.encoderQuality",
        json!({ "encoders": [] }),
        &[],
    )));
    let run = p.drive(no_calls);
    let got: EncoderQualityResult = serde_json::from_value(run.result().clone()).unwrap();
    assert_eq!(got.check_version, QUALITY_CHECK_VERSION);
    // Each check names the adapter it ran on, as its capability row does.
    for c in &got.checks {
        eprintln!("checked {} {:?} on {:?}", c.backend, c.codec, c.adapter);
    }
}

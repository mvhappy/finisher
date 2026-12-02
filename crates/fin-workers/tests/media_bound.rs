//! A media job reads its inputs by name, through the binding its host wrote (#327, arch D38,
//! plan `2026-11-23-arch-job-inputs.md` Task 3): a job without its binding fails, and a warm
//! worker's second job reaches only its own inputs.
// Tests build fixtures by path (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

use crate::media_support;
use crate::support;

use fin_jobs::HostMsg;
use fin_media::jobs::{Bound, InputName, LookResult};
use media_support::{Fixture, gpu_or_skip, r, worker_env};
use support::{End, Job, Proc, bound_file, no_calls, spawn_with};

const FILES: [&str; 3] = ["in/snapshot.json", "in/manifest.json", "out/"];

fn look(p: &mut Proc, fx: &Fixture, job: &Job) -> support::Run {
    let params = serde_json::to_value(fx.params(&[r("1")])).unwrap();
    p.send(&HostMsg::Start(job.start("media.look", params, &FILES)));
    p.drive(no_calls)
}

#[test]
fn a_missing_binding_file_fails_the_job() {
    let fx = Fixture::new();
    let job = fx.job(None);
    std::fs::remove_file(job.path(fin_media::jobs::BINDING_FILE)).unwrap();
    let mut p = spawn_with(&["media"], &worker_env());
    p.hello();
    let run = look(&mut p, &fx, &job);
    let End::Error(e) = &run.end else {
        panic!("{:?}", run.end)
    };
    assert_eq!(e.code, "JOB_INPUT_INVALID", "{e:?}");
    assert_eq!(e.details["file"], fin_media::jobs::BINDING_FILE);
}

#[test]
fn a_listed_input_without_a_binding_is_the_hosts_fault() {
    let fx = Fixture::new();
    let av1 = InputName::asset(&fx.av1_id).unwrap();
    let job = fx.job(None);
    let path = job.path(fin_media::jobs::BINDING_FILE);
    let mut b: fin_media::jobs::InputBinding =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    b.inputs.remove(&av1);
    std::fs::write(&path, serde_json::to_vec(&b).unwrap()).unwrap();
    let mut p = spawn_with(&["media"], &worker_env());
    p.hello();
    let run = look(&mut p, &fx, &job);
    let End::Error(e) = &run.end else {
        panic!("{:?}", run.end)
    };
    assert_eq!(e.code, "JOB_FAILED", "{e:?}");
    assert_eq!(e.details["reason"], "unboundInput");
    assert_eq!(e.details["input"], av1.as_str());
}

#[test]
fn a_warm_worker_serves_a_second_job_with_other_bindings() {
    if !gpu_or_skip("a_warm_worker_serves_a_second_job_with_other_bindings") {
        return;
    }
    let fx = Fixture::new();
    let av1 = InputName::asset(&fx.av1_id).unwrap();
    let mut p = spawn_with(&["media", "--warm"], &worker_env());
    assert!(p.hello().warm);
    let first: LookResult =
        serde_json::from_value(look(&mut p, &fx, &fx.job(None)).result().clone()).unwrap();
    assert!(first.skipped.is_empty(), "{:?}", first.skipped);
    assert_eq!(first.stats.sources_opened, 1);
    // The second job binds the same asset absent: the first job's open source is not reached
    // by its name.
    fx.bind(av1.clone(), Bound::absent(None));
    let second: LookResult =
        serde_json::from_value(look(&mut p, &fx, &fx.job(None)).result().clone()).unwrap();
    assert_eq!(second.skipped[0].code, "ORIGINALS_MISSING");
    assert_eq!(second.skipped[0].details["asset"], fx.av1_id.as_str());
    assert_eq!(second.stats.sources_reused, 0);
    // Bound again, the third job reads through the open source.
    fx.bind(av1, bound_file(&fx.av1));
    let third: LookResult =
        serde_json::from_value(look(&mut p, &fx, &fx.job(None)).result().clone()).unwrap();
    assert!(third.skipped.is_empty(), "{:?}", third.skipped);
    assert_eq!(third.stats.sources_reused, 1);
}

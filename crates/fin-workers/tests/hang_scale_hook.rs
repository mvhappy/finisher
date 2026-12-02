//! #982 (orch decision c16332, option a): a test build's worker multiplies its sessions' hang
//! deadlines (`ENCODER_HUNG`, `DECODER_HUNG`) by `FIN_TEST_HANG_SCALE`, so the media tests, which run beside every other test
//! binary on a loaded host, are not cut by the product's wall-clock watchdog (Decision 20). The
//! product limits are unchanged: a worker without the variable, as every release worker is (the
//! variable is read only under `test-hooks`), keeps the unscaled deadline.

use crate::media_support;
use crate::support;

use fin_jobs::HostMsg;
use media_support::{TEST_HANG_SCALE, host_env, unscaled_worker_env};
use serde_json::json;
use support::{Job, no_calls, spawn_with};

/// The encoder deadline a `test` worker's sessions use (`test.qos`: 2 s, scaled), in ms.
fn encoder_hang_ms(env: &[(&str, String)]) -> u64 {
    let mut w = spawn_with(&["test"], env);
    w.hello();
    let job = Job::new();
    w.send(&HostMsg::Start(job.start(
        "test.qos",
        json!({ "waitMs": 0 }),
        &[],
    )));
    let run = w.drive(no_calls);
    run.result()["encoderHangMs"].as_u64().unwrap()
}

#[test]
fn the_watchdog_keeps_the_unscaled_limit_without_the_hook() {
    // A worker as a release host starts it: no test variable, Decision 20's 2 s floor.
    assert_eq!(encoder_hang_ms(&[]), 2_000);
}

#[test]
fn the_test_scale_multiplies_the_workers_encoder_deadline() {
    let scale = TEST_HANG_SCALE.to_string();
    assert_eq!(
        encoder_hang_ms(&[("FIN_TEST_HANG_SCALE", scale.clone())]),
        2_000 * u64::from(TEST_HANG_SCALE)
    );
    // Every media test's worker gets it from the environment a host would give it.
    assert!(host_env().contains(&("FIN_TEST_HANG_SCALE", scale)));
    // A test that waits out a hang deadline runs at the product's own.
    assert!(
        unscaled_worker_env()
            .iter()
            .all(|(k, _)| *k != "FIN_TEST_HANG_SCALE")
    );
}

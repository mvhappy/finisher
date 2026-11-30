//! A look's cancel (#555), driven over the envelope: a warm test-hooks worker whose first AV1
//! decoder is a fake `d3d11va` whose session never answers (`FIN_TEST_FAKE_DECODER`). The
//! readers the open cache hands out carry the running job's cancel (`MediaFamily::run`), so a
//! cancel ends the look's wait on that session with `JOB_CANCELLED`, the job's error, not a
//! layer issue. A cancel latches the session dead, so the job's end closes the cache's
//! sources (`OpenCache::end_job`): the next look of the same worker opens its source again.

mod media_support;
mod support;

use std::time::{Duration, Instant};

use fin_jobs::HostMsg;
use fin_media::backend::VendorClass;
use fin_media::jobs::LookResult;
use media_support::{Fixture, gpu_or_skip, r};
use support::{Job, Proc, no_calls, spawn_with};

/// Starts a look of the fixture's first second on `p`, the OS decoder tried before the fake
/// (class `gpu`) avoided where there is one, as a host that planned without it would.
fn start(p: &mut Proc, fx: &Fixture, job: &Job) {
    let mut start = job.start(
        "media.look",
        serde_json::to_value(fx.params(&[r("1/3")])).unwrap(),
        &["in/snapshot.json", "in/manifest.json", "out/"],
    );
    let os = media_support::av1_decoder();
    if os.1 == VendorClass::Os {
        start.job.extra = Some(serde_json::json!({
            "avoid": { "decoders": [{ "backend": os.0, "codec": "av1" }] }
        }));
    }
    p.send(&HostMsg::Start(start));
}

#[test]
fn a_cancelled_look_is_the_jobs_error_and_leaves_no_source_behind() {
    if !gpu_or_skip("a_cancelled_look_is_the_jobs_error_and_leaves_no_source_behind") {
        return;
    }
    let fx = Fixture::new();
    let mut env = media_support::unscaled_worker_env();
    env.push(("FIN_TEST_FAKE_DECODER", "d3d11va:av1:hang".into()));
    let mut p = spawn_with(&["media", "--warm"], &env);
    assert!(p.hello().warm);
    let first = fx.job(None);
    start(&mut p, &fx, &first);
    // Long enough to reach the decode, well inside the session's deadline (120 frames: 4 s).
    std::thread::sleep(Duration::from_millis(1500));
    let cancelled = Instant::now();
    p.cancel("j1");
    let run = p.drive(no_calls);
    let took = cancelled.elapsed();
    assert_eq!(run.error().code, "JOB_CANCELLED", "{:?}", run.end);
    assert!(
        took < Duration::from_secs(2),
        "answered {took:?} after the cancel"
    );
    // The next look opens its source again (the fake hangs again: past the deadline the
    // session falls back to the software decoder, which draws it).
    let second = fx.job(None);
    start(&mut p, &fx, &second);
    let next: LookResult = serde_json::from_value(p.drive(no_calls).result().clone()).unwrap();
    assert!(next.skipped.is_empty(), "{:?}", next.skipped);
    assert_eq!(
        (next.stats.sources_opened, next.stats.sources_reused),
        (1, 0),
        "the cancelled job's source is not reused: {:?}",
        next.stats
    );
}

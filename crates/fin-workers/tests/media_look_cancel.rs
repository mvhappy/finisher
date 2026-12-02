//! A look's cancel (#555), driven over the envelope: a warm test-hooks worker whose first AV1
//! decoder is a fake `d3d11va` whose first session never answers (`FIN_TEST_FAKE_DECODER`). The
//! readers the open cache hands out carry the running job's cancel (`MediaFamily::run`), so a
//! cancel ends the look's wait on that session with `JOB_CANCELLED`, the job's error, not a
//! layer issue. A cancel latches the session dead, so the job's end closes the cache's
//! sources (`OpenCache::end_job`): the next look of the same worker opens its source again.

use crate::media_support;
use crate::support;

use fin_codecs::testing::fake::HANG_NOTICE;
use fin_jobs::HostMsg;
use fin_media::backend::VendorClass;
use fin_media::jobs::LookResult;
use media_support::{Fixture, gpu_or_skip, r, worker_env};
use support::{Job, Proc, no_calls, spawn_watching_stderr};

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
    // The test hang scale (`worker_env`) puts the session's deadline (120 frames: 4 s) ten
    // minutes out, so only the cancel can end the first look's wait (#1019).
    let mut env = worker_env();
    env.push(("FIN_TEST_FAKE_DECODER", "d3d11va:av1:hangOnce".into()));
    let (mut p, stderr) = spawn_watching_stderr(&["media", "--warm"], &env);
    assert!(p.hello().warm);
    let first = fx.job(None);
    start(&mut p, &fx, &first);
    // The fake reports its session's `send` hanging: the look waits on the decode.
    stderr.wait_for(HANG_NOTICE);
    let run = p.cancel_and_drive("j1");
    assert_eq!(run.error().code, "JOB_CANCELLED", "{:?}", run.end);
    // The next look opens its source again (the fake's later sessions fail to open, so the
    // session takes the software decoder, which draws it).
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

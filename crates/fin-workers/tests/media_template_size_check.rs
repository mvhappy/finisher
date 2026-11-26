//! `media.templateSizeCheck` v1 (#238) in a real `fin-workers media` process: a cold worker
//! checks the dotLottie in `in/template.lottie` as `media.templateCheck` does, drawing its middle
//! frame and that frame with every slot set at the raster of a size class
//! (`template_class_raster`), and answers `{side, frames: 2, millis}`; a warm worker refuses the
//! kind, other bytes are `JOB_INPUT_INVALID`, a side that is no class `JOB_PARAMS_INVALID`. The
//! worker's address space is the class's (`template_size_limits`), and a plan past the frame's
//! budget is `MEDIA_LIMIT` (finisherd: `TEMPLATE_INVALID {reason: memory}`).
// Tests build fixtures by path (`scripts/clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

mod support;

use fin_jobs::HostMsg;
use fin_media::jobs::{TEMPLATE_CHECK_INPUT, TEMPLATE_SIZE_CLASSES, TemplateSizeCheckResult};
use serde_json::{Value, json};
use support::{Job, Proc, no_calls, spawn_with};

/// A 300 × 100, 30-frame template: a square whose colour is the slot `fill`. `name` is its `nm`
/// (the test hooks read their marker there).
fn template(name: &str) -> Value {
    let square: Value = serde_json::from_str(
        r#"{"ty":4,"ip":0,"op":30,"st":0,"sr":1,
          "ks":{"o":{"a":0,"k":100},"r":{"a":0,"k":0},"p":{"a":0,"k":[60,50,0]},
                "a":{"a":0,"k":[0,0,0]},"s":{"a":0,"k":[100,100,100]}},
          "shapes":[{"ty":"gr","it":[
            {"ty":"rc","d":1,"p":{"a":0,"k":[0,0]},"s":{"a":0,"k":[100,100]},"r":{"a":0,"k":20}},
            {"ty":"fl","c":{"a":0,"k":[1,0,0,1],"sid":"fill"},"o":{"a":0,"k":100},"r":1},
            {"ty":"tr","p":{"a":0,"k":[0,0]},"a":{"a":0,"k":[0,0]},"s":{"a":0,"k":[100,100]},
              "r":{"a":0,"k":0},"o":{"a":0,"k":100}}]}]}"#,
    )
    .unwrap();
    json!({
        "v": "5.7.0", "nm": name, "fr": 30, "ip": 0, "op": 30, "w": 300, "h": 100, "assets": [],
        "slots": { "fill": { "p": { "a": 0, "k": [1, 0, 0] } } },
        "layers": [square],
    })
}

fn blake3_of(job: &Job) -> String {
    blake3::hash(&std::fs::read(job.path(TEMPLATE_CHECK_INPUT)).unwrap())
        .to_hex()
        .to_string()
}

/// Starts a sized check of `animation` at `side` on `p`; `blake3`: the params' (else the file's).
fn start(p: &mut Proc, animation: &Value, side: u32, blake3: Option<&str>) -> Job {
    let job = Job::new();
    fin_probe::fixtures::write_dotlottie(&job.path(TEMPLATE_CHECK_INPUT), animation, true);
    p.hello();
    let b3 = blake3.map_or_else(|| blake3_of(&job), str::to_owned);
    let start = job.start(
        "media.templateSizeCheck",
        json!({ "asset": "a1", "fingerprint": "fp1:x", "blake3": b3, "side": side }),
        &[TEMPLATE_CHECK_INPUT],
    );
    p.send(&HostMsg::Start(start));
    job
}

fn cold() -> Proc {
    spawn_with(&["media"], &[])
}

#[test]
fn passes_fixture_at_each_class() {
    for side in TEMPLATE_SIZE_CLASSES {
        let mut p = cold();
        let job = start(&mut p, &template("ok"), side, None);
        let run = p.drive(no_calls);
        let r: TemplateSizeCheckResult = serde_json::from_value(run.result().clone()).unwrap();
        assert_eq!((r.side, r.frames), (side, 2), "{side}");
        assert_eq!(r.blake3, blake3_of(&job));
        eprintln!(
            "side {side}: {} ms, peak {:?} B",
            r.millis, r.peak_rss_bytes
        );
        assert!(
            p.wait().success(),
            "{side}: the cold worker exits after its job"
        );
    }
}

#[test]
fn refuses_warm() {
    let mut p = spawn_with(&["media", "--warm"], &[]);
    let _job = start(&mut p, &template("ok"), 1024, None);
    let run = p.drive(no_calls);
    assert_eq!(run.error().code, "JOB_KIND_UNKNOWN", "{:?}", run.error());
}

#[test]
fn refuses_other_bytes() {
    let mut p = cold();
    let other = blake3::hash(b"other").to_hex().to_string();
    let _job = start(&mut p, &template("ok"), 1024, Some(&other));
    let run = p.drive(no_calls);
    assert_eq!(run.error().code, "JOB_INPUT_INVALID", "{:?}", run.error());
    assert_eq!(run.error().details["expected"], other);
}

#[test]
fn refuses_unknown_side() {
    for side in [256, 3000, 16384] {
        let mut p = cold();
        let _job = start(&mut p, &template("ok"), side, None);
        let run = p.drive(no_calls);
        assert_eq!(
            run.error().code,
            "JOB_PARAMS_INVALID",
            "{side}: {:?}",
            run.error()
        );
    }
}

#[cfg(feature = "test-hooks")]
#[test]
fn plan_over_budget_is_media_limit() {
    // A plan limit of 32 MiB (test hook) holds the 2048 class's canvas (2048 × 683: 11 MiB), not
    // the 4096 class's (4096 × 1366: 45 MiB).
    let t = template("fin-test:templateCheck:planLimit:32");
    let mut p = cold();
    let _job = start(&mut p, &t, 2048, None);
    assert_eq!(p.drive(no_calls).result()["frames"], 2);
    let mut p = cold();
    let _job = start(&mut p, &t, 4096, None);
    let run = p.drive(no_calls);
    assert_eq!(run.error().code, "MEDIA_LIMIT", "{:?}", run.error());
    assert_eq!(run.error().details["limit"], "lottieBytes");
}

#[cfg(all(unix, feature = "test-hooks"))]
mod hooks {
    use std::os::unix::process::ExitStatusExt;

    use super::*;

    /// A template that fails only at large sizes (`crashAtSide:4096`) passes below and crashes
    /// the worker at and above.
    #[test]
    fn test_hook_crash_only_at_large_side() {
        let t = template("fin-test:templateCheck:crashAtSide:4096");
        for side in [1024, 2048] {
            let mut p = cold();
            let _job = start(&mut p, &t, side, None);
            assert_eq!(p.drive(no_calls).result()["frames"], 2, "{side}");
        }
        for side in [4096, 8192] {
            let mut p = cold();
            let _job = start(&mut p, &t, side, None);
            let status = p.wait();
            assert_eq!(status.signal(), Some(libc::SIGABRT), "{side}: {status:?}");
        }
    }

    /// The worker's address space is its class's: 1.25 GiB reserved (not touched) fits a 4096
    /// check's 2 GiB, and aborts a 2048 check's 1 GiB.
    #[cfg(target_os = "linux")]
    #[test]
    fn address_space_is_by_class() {
        let t = template("fin-test:templateCheck:reserve:1280");
        let mut p = cold();
        let _job = start(&mut p, &t, 4096, None);
        assert_eq!(p.drive(no_calls).result()["frames"], 2);
        let mut p = cold();
        let _job = start(&mut p, &t, 2048, None);
        let status = p.wait();
        assert_eq!(status.signal(), Some(libc::SIGABRT), "{status:?}");
    }
}

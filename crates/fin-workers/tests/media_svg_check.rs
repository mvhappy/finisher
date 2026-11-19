//! `media.svgCheck` v2 (6D Decisions 13 and 29) in a real `fin-workers media`
//! process: a cold worker converts `in/svg.svg`, draws its largest raster and answers its size,
//! font families, BLAKE3 and time; what the pre-pass or the conversion refuses is the job's
//! error; a warm worker refuses the kind. With `test-hooks`, the marker comments end the process
//! the ways finisherd maps (a crash, a hang, an allocation past the address-space limit).
// Tests build fixtures by path (`scripts/clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

mod support;

use fin_jobs::HostMsg;
use fin_media::Size;
use fin_media::jobs::SvgCheckResult;
use serde_json::json;
use support::{Job, Proc, no_calls, spawn_with};

const NS: &str = r#"xmlns="http://www.w3.org/2000/svg""#;

fn svg(body: &str) -> String {
    format!(r#"<svg {NS} width="64" height="32" viewBox="0 0 64 32">{body}</svg>"#)
}

fn start(p: &mut Proc, text: &str) -> Job {
    let job = Job::new();
    std::fs::write(job.path("in/svg.svg"), text).unwrap();
    p.hello();
    let start = job.start(
        "media.svgCheck",
        json!({ "fingerprint": "fp1:x", "blake3": blake3::hash(text.as_bytes()).to_hex().to_string() }),
        &["in/svg.svg"],
    );
    p.send(&HostMsg::Start(start));
    job
}

fn cold() -> Proc {
    spawn_with(&["media"], &[])
}

#[test]
fn check_converts_and_draws_the_largest_raster() {
    let text = svg(
        r##"<rect width="10" height="10" fill="#f00"/><text font-family="Inter">a</text><text>b</text>"##,
    );
    let mut p = cold();
    let _job = start(&mut p, &text);
    let run = p.drive(no_calls);
    let r: SvgCheckResult = serde_json::from_value(run.result().clone()).unwrap();
    assert_eq!(r.fingerprint, "fp1:x");
    assert_eq!(r.size, Size::new(64, 32));
    assert_eq!(r.fonts, ["Inter", "serif"]);
    assert_eq!(
        r.raster,
        fin_graphics::svg::largest_raster(Size::new(64, 32))
    );
    assert_eq!(r.raster, Size::new(4096, 2048));
    assert_eq!(r.blake3, blake3::hash(text.as_bytes()).to_hex().as_str());
    // The worker's own resident high-water mark (second review of 455bb558, B; the raster's
    // untouched zeroed pages are not resident, so it is less than its 32 MiB: 27 MiB here).
    // Windows reports none (its job object's limit is exact).
    if cfg!(unix) {
        let peak = r.peak_rss_bytes.expect("a peak on unix");
        assert!(peak > 1 << 20, "{peak}");
    }
    // A cold worker serves one job and exits.
    assert!(p.wait().success());
}

#[test]
fn refusals_are_the_jobs_error() {
    for (body, code) in [
        ("<script>x</script>", "SVG_UNSAFE"),
        // The pre-pass cannot see an embedded image's bytes; the conversion refuses them.
        (
            r#"<image width="4" height="2" href="data:image/png;base64,bm90IGEgcG5n"/>"#,
            "SVG_UNSAFE",
        ),
        ("<g>", "SVG_INVALID"),
    ] {
        let mut p = cold();
        let _job = start(&mut p, &svg(body));
        let run = p.drive(no_calls);
        assert_eq!(run.error().code, code, "{body}: {:?}", run.error());
    }
}

/// The params name the bytes' BLAKE3 (6D Decision 29): other bytes are refused, never checked.
#[test]
fn other_bytes_than_the_params_blake3_are_refused() {
    let mut p = cold();
    let job = Job::new();
    std::fs::write(job.path("in/svg.svg"), svg("")).unwrap();
    p.hello();
    let other = blake3::hash(b"other").to_hex().to_string();
    let start = job.start(
        "media.svgCheck",
        json!({ "fingerprint": "fp1:x", "blake3": other }),
        &["in/svg.svg"],
    );
    p.send(&HostMsg::Start(start));
    let run = p.drive(no_calls);
    assert_eq!(run.error().code, "JOB_INPUT_INVALID", "{:?}", run.error());
    assert_eq!(run.error().details["expected"], other);
}

#[test]
fn a_warm_worker_refuses_the_check() {
    let mut p = spawn_with(&["media", "--warm"], &[]);
    let _job = start(&mut p, &svg(""));
    let run = p.drive(no_calls);
    assert_eq!(run.error().code, "JOB_KIND_UNKNOWN", "{:?}", run.error());
}

#[cfg(all(unix, feature = "test-hooks"))]
mod hooks {
    use std::os::unix::process::ExitStatusExt;
    use std::time::{Duration, Instant};

    use super::*;

    #[test]
    fn crash_marker_aborts() {
        let mut p = cold();
        let _job = start(&mut p, &svg("<!--fin-test:svgCheck:crash-->"));
        let status = p.wait();
        assert_eq!(status.signal(), Some(libc::SIGABRT), "{status:?}");
    }

    /// A peak the job host's 1 s sampler would miss (300 ms) is in the reported peak.
    #[test]
    fn a_brief_peak_is_in_the_reported_peak() {
        let mut p = cold();
        let _job = start(&mut p, &svg("<!--fin-test:svgCheck:peak200-->"));
        let run = p.drive(no_calls);
        let r: SvgCheckResult = serde_json::from_value(run.result().clone()).unwrap();
        let peak = r.peak_rss_bytes.expect("a peak on unix");
        assert!(peak >= 200 << 20, "{peak}");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_allocation_past_the_address_space_limit_aborts() {
        let mut p = cold();
        let _job = start(&mut p, &svg("<!--fin-test:svgCheck:burst-->"));
        let status = p.wait();
        assert_eq!(status.signal(), Some(libc::SIGABRT), "{status:?}");
    }

    #[test]
    fn hang_marker_never_answers() {
        let mut p = cold();
        let _job = start(&mut p, &svg("<!--fin-test:svgCheck:hang-->"));
        let until = Instant::now() + Duration::from_secs(2);
        while Instant::now() < until {
            assert!(p.try_wait().is_none(), "the hung check exited");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

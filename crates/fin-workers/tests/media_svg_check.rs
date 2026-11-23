//! `media.svgCheck` v2 (6D Decisions 13 and 29) in a real `fin-workers media`
//! process: a cold worker converts `in/svg.svg`, draws its largest raster and answers its size,
//! font families, BLAKE3 and time; what the pre-pass or the conversion refuses is the job's
//! error; a warm worker refuses the kind. With `test-hooks`, the marker comments end the process
//! the ways finisherd maps (a crash, a hang, an allocation past the address-space limit). With
//! faces (#275) it converts with exactly those font files and bounds its text by them first
//! (#130).
// Tests build fixtures by path (`scripts/clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

mod support;

use fin_jobs::HostMsg;
use fin_media::Size;
use fin_media::jobs::{SvgCheckResult, SvgFace, svg_check_font};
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

/// A check with faces (#275): each named font file is the job's `in/fonts/<sha256>` grant.
fn start_with(p: &mut Proc, text: &str, fonts: &[&[u8]], grant: bool) -> Job {
    let job = Job::new();
    std::fs::write(job.path("in/svg.svg"), text).unwrap();
    std::fs::create_dir_all(job.path("in/fonts")).unwrap();
    let mut faces = Vec::new();
    let mut grants = vec!["in/svg.svg".to_string()];
    for f in fonts {
        let sha = fin_fonts::sha256_hex(f);
        std::fs::write(job.path(&svg_check_font(&sha)), f).unwrap();
        faces.push(json!({ "sha256": sha, "face": 0 }));
        if grant {
            grants.push(svg_check_font(&sha));
        }
    }
    let grants: Vec<&str> = grants.iter().map(String::as_str).collect();
    p.hello();
    let start = job.start(
        "media.svgCheck",
        json!({
            "fingerprint": "fp1:x",
            "blake3": blake3::hash(text.as_bytes()).to_hex().to_string(),
            "faces": faces,
        }),
        &grants,
    );
    p.send(&HostMsg::Start(start));
    job
}

/// The check converts with exactly the faces its params name and answers them (#275).
#[test]
fn check_converts_with_its_faces() {
    let sans = fin_testfonts::test_sans();
    let text = svg(r#"<text y="20" font-family="TestSans">abc</text>"#);
    let mut p = cold();
    let _job = start_with(&mut p, &text, &[&sans], true);
    let run = p.drive(no_calls);
    let r: SvgCheckResult = serde_json::from_value(run.result().clone()).unwrap();
    let face = SvgFace {
        sha256: fin_fonts::sha256_hex(&sans),
        face: 0,
    };
    assert_eq!(r.faces, [face]);
    assert_eq!(r.fonts, ["TestSans"]);
    // A face without its grant, or whose file is other bytes, is refused: never fewer faces.
    let mut p = cold();
    let _job = start_with(&mut p, &text, &[&sans], false);
    let run = p.drive(no_calls);
    assert_eq!(run.error().code, "JOB_INPUT_INVALID", "{:?}", run.error());
    // Other bytes in the face's file, or a face the file does not hold.
    let sha = fin_fonts::sha256_hex(&sans);
    for (bytes, face) in [(&b"other bytes"[..], 0), (&sans[..], 3)] {
        let mut p = cold();
        let job = Job::new();
        std::fs::write(job.path("in/svg.svg"), &text).unwrap();
        std::fs::create_dir_all(job.path("in/fonts")).unwrap();
        std::fs::write(job.path(&svg_check_font(&sha)), bytes).unwrap();
        p.hello();
        let font = svg_check_font(&sha);
        let start = job.start(
            "media.svgCheck",
            json!({
                "fingerprint": "fp1:x",
                "blake3": blake3::hash(text.as_bytes()).to_hex().to_string(),
                "faces": [{ "sha256": sha, "face": face }],
            }),
            &["in/svg.svg", &font],
        );
        p.send(&HostMsg::Start(start));
        let run = p.drive(no_calls);
        assert_eq!(
            run.error().code,
            "JOB_INPUT_INVALID",
            "{face}: {:?}",
            run.error()
        );
    }
}

/// #130: with its faces the check bounds the text before shaping. The issue's inputs (within
/// the face-independent bounds): 99,990 positioned characters, and 198,000 of a 1,000-point
/// glyph, are refused `SVG_UNSAFE` by the text bound (not by the worker's memory limit, so before
/// that memory is spent); without faces, nothing is laid out and both pass.
#[test]
fn text_past_the_bound_is_refused_before_shaping() {
    let complex = fin_testfonts::test_complex();
    let xs: Vec<String> = (0..99_990).map(|i| i.to_string()).collect();
    let positioned = svg(&format!(
        r#"<text y="20" font-family="TestComplex" x="{}">{}</text>"#,
        xs.join(" "),
        "a".repeat(99_990)
    ));
    let line = fin_testfonts::COMPLEX_CHAR.to_string().repeat(198);
    let many =
        svg(&format!(r#"<text y="20" font-family="TestComplex">{line}</text>"#).repeat(1000));
    for text in [positioned, many] {
        let mut p = cold();
        let _job = start_with(&mut p, &text, &[&complex], true);
        let run = p.drive(no_calls);
        let e = run.error();
        assert_eq!(e.code, "SVG_UNSAFE", "{e:?}");
        let reason = e.details["reason"].as_str().unwrap();
        assert!(
            reason.contains("to lay out with the pinned faces"),
            "{reason}"
        );
        let mut p = cold();
        let _job = start(&mut p, &text);
        let run = p.drive(no_calls);
        let r: SvgCheckResult = serde_json::from_value(run.result().clone()).unwrap();
        assert!(r.faces.is_empty());
        assert_eq!(r.fonts, ["TestComplex"]);
    }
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

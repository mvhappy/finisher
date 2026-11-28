//! `media.encoderQuality` (6E Task 30) driven over the envelope as `finisherd` drives it: the
//! check opens the capability probe's GPU before it probes (6E Batch J review, Windows dual
//! GPU), and a machine without a usable GPU still answers, as `media.capabilities` answers
//! `gpu: null`.
// Tests build fixtures by path (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

mod media_support;
#[cfg(target_os = "macos")]
mod render_support;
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

/// macOS (6E Task 34, OD4): the check runs on VideoToolbox's hardware H.264 encoder and passes
/// it at T5's export floor (every frame ≥ 38 dB and ≥ 0.97 SSIM, the 60 frames back, within the
/// size cap); with that verdict in the answer an export takes VideoToolbox, qualified. The
/// measurement is printed (`--nocapture`) and recorded in spec 6 §6.1.
#[cfg(target_os = "macos")]
#[test]
fn vt_hardware_qualification_recorded() {
    use fin_media::VideoCodec;
    use fin_media::export::choose::{self, CapsView, Os};
    use fin_media::export::template::find;
    use fin_media::jobs::{CHECK_FRAMES, PSNR_FLOOR, SSIM_FLOOR};

    let (caps, checks) = render_support::checked_answer(VideoCodec::H264);
    let row = (caps.encoders.iter())
        .find(|e| e.backend == "videotoolbox" && e.codec == VideoCodec::H264 && e.hw);
    let Some(row) = row else {
        assert!(
            std::env::var("FIN_REQUIRE_PLATFORM_CODECS").as_deref() != Ok("1"),
            "FIN_REQUIRE_PLATFORM_CODECS=1 but VideoToolbox encodes no H.264 on hardware here"
        );
        eprintln!("notice: no hardware VideoToolbox H.264 encoder here; skipped");
        return;
    };
    let c = (checks.iter())
        .find(|c| c.backend == "videotoolbox" && c.codec == VideoCodec::H264)
        .expect("the check ran on VideoToolbox's H.264 encoder");
    let worst = c.worst.expect("frames came back to measure");
    eprintln!(
        "VideoToolbox H.264 (hardware) export check: pass {}, worst {:.2} dB / {:.4}, {} fps, {} frames, {} bytes",
        c.pass, worst.psnr, worst.ssim, c.fps, c.frames, c.bytes
    );
    assert!(c.pass, "{c:?}");
    assert!(c.failure.is_none() && c.code.is_none(), "{c:?}");
    assert!(
        worst.psnr >= PSNR_FLOOR && worst.ssim >= SSIM_FLOOR,
        "{c:?}"
    );
    assert_eq!(c.frames, CHECK_FRAMES);
    assert_eq!(c.adapter, row.adapter, "the check names the row's adapter");
    // The verdict in the answer: an export takes VideoToolbox, qualified, and only it.
    let social = find("social-9x16-1080p").unwrap();
    let e = choose::encoders(social, &CapsView::V2(&caps), Os::MacOs).unwrap();
    let video: Vec<_> = (e.video.candidates.iter())
        .map(|c| (c.backend.as_str(), c.hw, c.qualified.is_some()))
        .collect();
    assert_eq!(video, [("videotoolbox", true, true)]);
}

/// Review finding 5: the Windows variables a test's worker starts with are exactly the ones
/// `finisherd` passes every child (`ALLOWED_WINDOWS` in `apps/finisherd/src/env.ts`), so a
/// change on either side fails here instead of drifting (on every OS: the list is read as text).
#[test]
fn windows_child_env_is_finisherds() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../apps/finisherd/src/env.ts"
    );
    let text = std::fs::read_to_string(path).unwrap();
    let line = (text.lines())
        .find(|l| l.trim_start().starts_with("const ALLOWED_WINDOWS = ["))
        .expect("ALLOWED_WINDOWS in env.ts");
    let list = &line[line.find('[').unwrap() + 1..line.find(']').unwrap()];
    let names: Vec<&str> = (list.split(','))
        .map(|n| n.trim().trim_matches('"'))
        .filter(|n| !n.is_empty())
        .collect();
    assert_eq!(names, media_support::WINDOWS_CHILD_ENV, "{path}");
}

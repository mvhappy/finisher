//! The OS H.264 exports' platform rows (6E plan Tasks 20–21). The T5 rows of each OS are in
//! `media_render_t5.rs`, its A1 and AAC priming rows in `media_render_a1.rs`, its encoder-hang
//! row with the encode pipeline's fakes (`src/media/render_encode_test.rs`).
//!
//! - **Windows 11** (Task 21): an N edition without the Media Feature Pack (Media Foundation
//!   hidden by the test hook) answers a capability report with no H.264 or AAC encoder, so the
//!   export's encoder choice refuses an H.264 template with `EXPORT_TEMPLATE_UNSUPPORTED` and
//!   the `mediaFeaturePack` fix.
//! - **macOS** (Task 20): the machine's answer chooses VideoToolbox (class `os`, hardware, the
//!   only H.264 candidate) and AudioToolbox for the social template; an iPhone's portrait HEVC
//!   HLG clip from `FIN_MEDIA_FIXTURES` (`FIN_REQUIRE_MEDIA=1` makes its absence fail) is
//!   tone-mapped by the OS decode path (`toneMapped: os`) and exported as H.264 SDR BT.709.
//! - **macOS** (Task 34, OD4): unqualified VideoToolbox hardware is never chosen, by the
//!   preflight or the worker; a `software` H.264 template is refused with `softwareOnly` where
//!   VideoToolbox gives no software session (Apple silicon).
// Tests build fixtures and read outputs by path (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]
#![cfg(any(windows, target_os = "macos"))]

#[cfg(target_os = "macos")]
use crate::media_support;
#[cfg(target_os = "macos")]
use crate::render_support;
#[cfg(target_os = "macos")]
use crate::support;

use fin_media::export::choose::{self, CapsView, Os};
use fin_media::export::template::fixture;
#[cfg(windows)]
use fin_media::jobs::{MediaCapabilities, WorkerInfo, WorkerSandbox};

#[cfg(windows)]
fn answer(r: &fin_codecs::probe::Report) -> MediaCapabilities {
    MediaCapabilities {
        codecs: r.codecs.clone(),
        audio: r.audio.clone(),
        encoders: r.encoders.clone(),
        excluded: r.excluded.clone(),
        dropped: r.dropped.clone(),
        provisional: r.provisional,
        gpu: None,
        worker: WorkerInfo {
            version: "test".into(),
            render_version: fin_media::RENDER_VERSION,
            sandbox: WorkerSandbox::None,
            shader_digest: None,
            quality_check: None,
        },
    }
}

#[cfg(windows)]
#[test]
fn n_edition_refused_with_feature_pack_fix() {
    // This machine's own answer exports H.264 through Microsoft's MFT and AAC through Media
    // Foundation.
    let caps = answer(&fin_codecs::probe::capabilities());
    let social = fixture("social-9x16-1080p").unwrap();
    let e = choose::encoders(social, &CapsView::V2(&caps), Os::Windows).unwrap();
    assert_eq!(e.video.candidates[0].backend, "mf-ms");
    assert_eq!(e.audio.candidates[0].backend, "mediafoundation");
    // The same machine as an N edition: refused, with the Media Feature Pack as the fix.
    fin_codecs::mf::testing::hide_media_foundation(true);
    let caps = answer(&fin_codecs::probe::capabilities());
    fin_codecs::mf::testing::hide_media_foundation(false);
    let e = choose::encoders(social, &CapsView::V2(&caps), Os::Windows).unwrap_err();
    assert_eq!(e.code, "EXPORT_TEMPLATE_UNSUPPORTED", "{e:?}");
    let missing = e.details["missing"].as_array().unwrap();
    let h264 = missing
        .iter()
        .find(|m| m["codec"] == "h264")
        .expect("H.264 missing");
    assert!(
        h264["guidance"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| g == "mediaFeaturePack"),
        "{e:?}"
    );
    assert!(
        e.fix
            .as_deref()
            .unwrap_or("")
            .contains("Media Feature Pack"),
        "{e:?}"
    );
    // AAC too: the N edition's answer lists no AAC encoder, with the same guidance.
    let aac = missing
        .iter()
        .find(|m| m["codec"] == "aac")
        .expect("AAC missing");
    assert_eq!(aac["reason"], "noEncoder", "{e:?}");
    assert!(
        (aac["guidance"].as_array().unwrap().iter()).any(|g| g == "mediaFeaturePack"),
        "{e:?}"
    );
}

/// The machine's own answer, once VideoToolbox's hardware encoder passed this machine's
/// export check (OD4, 6E Task 31), exports the social template through VideoToolbox (class
/// `os`, hardware: the job takes the `hwenc` pool) and AudioToolbox, and lists no second H.264
/// candidate (so a VideoToolbox hang has none to fall back to: `vt_hang_falls_back_none_left`).
#[cfg(target_os = "macos")]
#[test]
fn social_chooses_videotoolbox_and_audiotoolbox() {
    use fin_media::backend::VendorClass;
    let caps = render_support::answer(fin_media::VideoCodec::H264, true);
    let social = fixture("social-9x16-1080p").unwrap();
    let e = match choose::encoders(social, &CapsView::V2(&caps), Os::MacOs) {
        Ok(e) => e,
        Err(e) => {
            assert!(
                std::env::var("FIN_REQUIRE_PLATFORM_CODECS").as_deref() != Ok("1"),
                "FIN_REQUIRE_PLATFORM_CODECS=1 but the social template is refused: {e:?}"
            );
            eprintln!(
                "notice: no H.264 or AAC export encoder here ({}); skipped",
                e.code
            );
            return;
        }
    };
    let video: Vec<_> = (e.video.candidates.iter())
        .map(|c| (c.backend.as_str(), c.class, c.hw))
        .collect();
    assert_eq!(video, [("videotoolbox", VendorClass::Os, true)]);
    assert!(
        e.video.candidates[0].qualified.is_some(),
        "the passed check"
    );
    assert_eq!(e.audio.candidates[0].backend, "audiotoolbox");
}

/// A one-second 320 × 180 project (an SVT-AV1 source of the frame-id pattern) for the rows
/// that only need the worker to plan its encoder; the temp dir lives as long as the project.
#[cfg(target_os = "macos")]
fn small_project() -> (tempfile::TempDir, fin_core::Project) {
    use fin_media::Size;
    use render_support::{Media, av1_clip, clip, project, q};
    let dir = tempfile::tempdir().unwrap();
    let path = std::fs::canonicalize(dir.path()).unwrap().join("a.mp4");
    let (size, rate) = (Size::new(320, 180), q("30"));
    av1_clip(&path, size, rate, 30, |i| {
        fin_media::frame_id::pattern(i, size.width, size.height, 34)
    });
    let media = Media {
        handle: "$a",
        path: &path,
        duration: q("1"),
        video: Some((size, rate, None)),
        audio: false,
    };
    let ops = vec![media.op(), clip("$c", "t1", q("0"), q("1"), "$a", q("0"))];
    (dir, project(rate, size, ops))
}

/// VideoToolbox's hardware H.264 row of this machine's answer, or `None` (skipped: a notice, a
/// failure under `FIN_REQUIRE_PLATFORM_CODECS=1`).
#[cfg(target_os = "macos")]
fn vt_hardware_or_skip(caps: &fin_media::jobs::MediaCapabilities) -> Option<bool> {
    let vt = (caps.encoders.iter())
        .find(|e| e.backend == "videotoolbox" && e.codec == fin_media::VideoCodec::H264);
    if vt.is_some_and(|e| e.hw) {
        return Some(true);
    }
    assert!(
        std::env::var("FIN_REQUIRE_PLATFORM_CODECS").as_deref() != Ok("1"),
        "FIN_REQUIRE_PLATFORM_CODECS=1 but VideoToolbox encodes no H.264 on hardware here"
    );
    eprintln!("notice: no hardware VideoToolbox H.264 encoder here; skipped");
    None
}

/// 6E Task 34 (OD4): VideoToolbox's hardware encoder that has not passed this machine's check
/// is never chosen. Preflight refuses the social template with `notQualified` and the requalify
/// fix; and a plan that lists it neither qualified nor as software (what `prepare` hands the
/// worker for it) leaves the worker no H.264 encoder (`CODEC_UNAVAILABLE`), so nothing is written. A
/// machine whose VideoToolbox session is software (`hw: false`, a VM) needs no check, so the
/// row does not apply there.
#[cfg(target_os = "macos")]
#[test]
fn unqualified_vt_hardware_not_chosen() {
    use render_support::{job, params, q, run};
    let caps = render_support::answer(fin_media::VideoCodec::H264, false);
    if vt_hardware_or_skip(&caps).is_none() {
        return;
    }
    let social = fixture("social-9x16-1080p").unwrap();
    let e = choose::encoders(social, &CapsView::V2(&caps), Os::MacOs).unwrap_err();
    assert_eq!(e.code, "EXPORT_TEMPLATE_UNSUPPORTED", "{e:?}");
    let missing = e.details["missing"].as_array().unwrap();
    let h264 = (missing.iter())
        .find(|m| m["codec"] == "h264")
        .expect("H.264");
    assert_eq!(h264["reason"], "notQualified", "{e:?}");
    assert!(
        (e.fix.as_deref().unwrap_or("")).contains("fin media caps --requalify"),
        "{e:?}"
    );
    // The worker's backstop: VideoToolbox in no list of the plan is never opened.
    let (_dir, p) = small_project();
    let mut params = params(&p, "social-9x16-1080p", q("0"), q("1"));
    params.qualified = Vec::new();
    params.software = Some(Vec::new());
    let job = job(&p);
    let e = run(&job, &params).error().clone();
    // VideoToolbox is dropped from the worker's encoders, so it has none for H.264.
    assert_eq!(
        (e.code.as_str(), &e.details["codec"]),
        ("CODEC_UNAVAILABLE", &serde_json::json!("h264")),
        "{e:?}"
    );
    assert!(!job.out().join("export.mp4").exists());
}

/// 6E Task 34 (OD4, Task 32): a `video.encoder: "software"` H.264 template on macOS. VideoToolbox
/// gives no software H.264 session on Apple silicon (`vt_software_encoder_found_or_recorded`),
/// so the answer lists no software H.264 encoder and the template is refused, qualified hardware
/// or not: `EXPORT_TEMPLATE_UNSUPPORTED {reason: softwareOnly}` with the `av1-web` offer. A plan
/// that takes VideoToolbox as software anyway fails in the worker (its software-held session
/// refuses the hardware one, `ENCODE_FAILED {reason: hardwareSession}`) and writes nothing. On a
/// Mac whose answer lists a software VideoToolbox row, the template exports through it instead.
#[cfg(target_os = "macos")]
#[test]
fn software_template_on_macos() {
    use fin_media::export::template::EncoderChoice;
    use render_support::{job, params, q, render, run};
    let caps = render_support::answer(fin_media::VideoCodec::H264, true);
    let mut social = fixture("social-9x16-1080p").unwrap().clone();
    social.video.encoder = EncoderChoice::Software;
    let software_vt = (caps.encoders.iter())
        .any(|e| e.backend == "videotoolbox" && e.codec == fin_media::VideoCodec::H264 && !e.hw);
    let (_dir, p) = small_project();
    let mut params = params(&p, "social-9x16-1080p", q("0"), q("1"));
    params.template = social.clone();
    if software_vt {
        // The OS gives a software session here: the template takes it.
        let e = choose::encoders(&social, &CapsView::V2(&caps), Os::MacOs).unwrap();
        assert_eq!(e.video.software(), ["videotoolbox"]);
        params.qualified = e.video.qualified();
        params.software = Some(e.video.software());
        let (_job, report) = render(&p, &params);
        assert_eq!(
            (report.video.encoder.as_str(), report.video.hw),
            ("videotoolbox", false)
        );
        return;
    }
    if vt_hardware_or_skip(&caps).is_none() {
        return;
    }
    let e = choose::encoders(&social, &CapsView::V2(&caps), Os::MacOs).unwrap_err();
    assert_eq!(e.code, "EXPORT_TEMPLATE_UNSUPPORTED", "{e:?}");
    assert_eq!(e.details["reason"], "softwareOnly", "{e:?}");
    assert_eq!(e.details["offer"], "av1-web", "{e:?}");
    let missing = e.details["missing"].as_array().unwrap();
    let h264 = (missing.iter())
        .find(|m| m["codec"] == "h264")
        .expect("H.264");
    assert_eq!(h264["reason"], "softwareOnly", "{e:?}");
    assert!(
        (e.fix.as_deref().unwrap_or("")).contains("av1-web"),
        "{e:?}"
    );
    // A plan that takes VideoToolbox as software anyway: refused in the worker, nothing written.
    params.qualified = Vec::new();
    params.software = Some(vec!["videotoolbox".into()]);
    let job = job(&p);
    let e = run(&job, &params).error().clone();
    assert_eq!(
        (e.code.as_str(), &e.details["reason"]),
        ("ENCODE_FAILED", &serde_json::json!("hardwareSession")),
        "{e:?}"
    );
    assert!(!job.out().join("export.mp4").exists());
}

/// An iPhone's portrait HEVC HLG clip (Dolby Vision 8.4, rotation 90; spec §13.3's real-footage
/// row) on a 1080 × 1920 timeline, exported with `social-9x16-1080p`: VideoToolbox decodes it
/// tone-mapped to BT.709 SDR (`toneMapped: os`), the export is H.264 tagged BT.709 with no HDR
/// boxes, every frame of the range decodes, and the worker's own verification passed (the
/// report answers only then).
#[cfg(target_os = "macos")]
#[test]
fn social_export_from_portrait_iphone_fixture() {
    use fin_codecs::FrameReader;
    use fin_container::{Demuxer, Limits};
    use fin_media::jobs::ToneMapped;
    use fin_media::{ColourTags, Size, Transfer, VideoCodec};
    use render_support::{Media, clip, each_frame, params, project, q, qualified, range, render};

    let Some(dir) = std::env::var_os("FIN_MEDIA_FIXTURES") else {
        assert!(
            std::env::var("FIN_REQUIRE_MEDIA").as_deref() != Ok("1"),
            "FIN_REQUIRE_MEDIA=1 but FIN_MEDIA_FIXTURES is unset"
        );
        eprintln!("notice: FIN_MEDIA_FIXTURES unset; the iPhone portrait export row skipped");
        return;
    };
    if !media_support::platform_gpu_or_skip("social_export_from_portrait_iphone_fixture") {
        return;
    }
    let path = std::path::PathBuf::from(dir).join("iphone-hevc-portrait.mov");
    let file = || std::fs::File::open(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
    let d = Demuxer::open(file(), &Limits::default()).unwrap();
    let v = d.info().video.clone().unwrap();
    assert_eq!(
        (v.codec, v.rotation, v.colour.transfer),
        (VideoCodec::Hevc, fin_media::Rotation::R90, Transfer::Hlg),
        "the fixture"
    );
    // The OS decode path tone-maps it.
    let mut r =
        FrameReader::open(file(), &Limits::default(), &fin_codecs::probe::backends()).unwrap();
    assert_eq!(r.backend().0, "videotoolbox");
    let f = r.frame(0).unwrap();
    assert_eq!(
        (f.colour, f.tone_mapped),
        (ColourTags::BT709, Some(ToneMapped::Os))
    );
    let rate = v.nominal_rate;
    let secs = q("2").min(d.info().duration);
    let p = project(
        rate,
        Size::new(1080, 1920),
        vec![
            Media {
                handle: "$v",
                path: &path,
                duration: d.info().duration,
                video: Some((v.coded, rate, Some(v.rotation))),
                audio: false,
            }
            .op(),
            clip("$c", "t1", q("0"), secs, "$v", q("0")),
        ],
    );
    // VideoToolbox's hardware encoder exports once it passed this machine's check (OD4).
    let params = qualified(params(&p, "social-9x16-1080p", q("0"), secs));
    let (job, report) = render(&p, &params);
    assert_eq!(
        (report.video.codec, report.video.encoder.as_str()),
        (VideoCodec::H264, "videotoolbox")
    );
    let out = job.out().join("export.mp4");
    let e = Demuxer::open(std::fs::File::open(&out).unwrap(), &Limits::default()).unwrap();
    let ev = e.video().unwrap();
    // `colr` (nclx) carries no siting: compare the rest.
    let tags = |c: ColourTags| (c.primaries, c.transfer, c.matrix, c.range);
    assert_eq!(
        tags(ev.colour),
        tags(ColourTags::BT709),
        "the export's colr"
    );
    assert!(ev.hdr.is_none_or(|h| h.is_empty()), "{:?}", ev.hdr);
    let n = each_frame(&out, |_, _| {});
    assert_eq!(n as u64, range(&p, params.from, params.to).frames);
    assert_eq!(report.verify.frames, n as u64);
    eprintln!(
        "iPhone portrait export: {n} frames, verify PSNR first {:?} last {:?}",
        report.verify.first.psnr, report.verify.last.psnr
    );
}

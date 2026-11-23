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
// Tests build fixtures and read outputs by path (`scripts/clippy-allow.json`).
#![allow(clippy::disallowed_methods)]
#![cfg(any(windows, target_os = "macos"))]

#[cfg(target_os = "macos")]
mod media_support;
#[cfg(target_os = "macos")]
mod render_support;
#[cfg(target_os = "macos")]
mod support;

use fin_media::export::choose::{self, CapsView, Os};
use fin_media::export::template::find;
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
    let social = find("social-9x16-1080p").unwrap();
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
    let social = find("social-9x16-1080p").unwrap();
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

/// Before VideoToolbox's hardware encoder passed this machine's check (OD4), the social
/// template is refused with `notQualified` and the requalify fix; the worker plan would hold
/// nothing for it. A machine whose VideoToolbox session is software (`hw: false`, a VM) needs no
/// check, so the row does not apply there.
#[cfg(target_os = "macos")]
#[test]
fn unqualified_videotoolbox_refused_not_qualified() {
    let caps = render_support::answer(fin_media::VideoCodec::H264, false);
    let vt = (caps.encoders.iter())
        .find(|e| e.backend == "videotoolbox" && e.codec == fin_media::VideoCodec::H264);
    let Some(vt) = vt.filter(|e| e.hw) else {
        assert!(
            std::env::var("FIN_REQUIRE_PLATFORM_CODECS").as_deref() != Ok("1"),
            "FIN_REQUIRE_PLATFORM_CODECS=1 but VideoToolbox encodes no H.264 on hardware here"
        );
        eprintln!("notice: no hardware VideoToolbox H.264 encoder here; skipped");
        return;
    };
    assert!(vt.export_quality.is_none());
    let social = find("social-9x16-1080p").unwrap();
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
    assert_eq!(ev.colour, ColourTags::BT709, "the export's colr");
    assert!(ev.hdr.is_none_or(|h| h.is_empty()), "{:?}", ev.hdr);
    let n = each_frame(&out, |_, _| {});
    assert_eq!(n as u64, range(&p, params.from, params.to).frames);
    assert_eq!(report.verify.frames, n as u64);
    eprintln!(
        "iPhone portrait export: {n} frames, verify PSNR first {:?} last {:?}",
        report.verify.first.psnr, report.verify.last.psnr
    );
}

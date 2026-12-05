//! The capability probe on Windows 11 (plan 6B-1 Task 8, Media Foundation half): the report of
//! this machine (Microsoft's decoders on the GPU through DXVA, the hardware encoder MFT passing
//! its clip with a session limit and its adapter's ids, Microsoft's encoder MFT listed); an N
//! edition (Media Foundation hidden by a hook) reported with `mediaFeaturePack` guidance; a
//! hardware encoder MFT that hangs left out (`excluded`, `hung`). Its own test binary: the hooks
//! are process-wide, and `tests/probe.rs` runs the probe too. A machine without a feature skips
//! with a notice; `FIN_REQUIRE_PLATFORM_CODECS=1` fails instead.

#![cfg(windows)]

use std::sync::Mutex;

use fin_codecs::mf;
use fin_codecs::probe;
use fin_media::VideoCodec::{self, Av1, H264, Hevc, Vp9};
use fin_media::jobs::{CapLevel, CodecCaps, Direction, ExclusionReason, GuidanceCode};

/// The process-wide hooks, one test at a time. It also keeps the hardware encoder sessions one at
/// a time (session limits, cancel and encode times): across processes (cargo-nextest) that is
/// `.config/nextest.toml`'s `win-media-foundation` group.
static HOOKS: Mutex<()> = Mutex::new(());

fn hooks() -> std::sync::MutexGuard<'static, ()> {
    HOOKS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn skip(what: &str) {
    assert!(
        std::env::var("FIN_REQUIRE_PLATFORM_CODECS").as_deref() != Ok("1"),
        "FIN_REQUIRE_PLATFORM_CODECS=1 but {what}"
    );
    eprintln!("notice: {what}; skipped");
}

/// A listed hardware H.264 encoder MFT that does not open (AMD's on a hybrid host outside an
/// interactive session, #493): the probe leaves it out, as designed, and the test accepts that
/// with a notice; `FIN_REQUIRE_HW_ENCODER=1` (a reference host) makes it a failure.
fn hw_encoder_did_not_open(what: &str) {
    assert!(
        std::env::var("FIN_REQUIRE_HW_ENCODER").as_deref() != Ok("1"),
        "FIN_REQUIRE_HW_ENCODER=1 but {what}"
    );
    eprintln!("notice: {what}; accepted (FIN_REQUIRE_HW_ENCODER=1 fails instead)");
}

fn row(r: &probe::Report, codec: VideoCodec, depth: u8) -> &CodecCaps {
    (r.codecs.iter())
        .find(|c| c.codec == codec && c.bit_depth == Some(depth))
        .unwrap()
}

fn names(row: &CodecCaps, direction: Direction) -> Vec<&str> {
    (row.backends.iter())
        .filter(|b| b.direction == direction)
        .map(|b| b.name.as_str())
        .collect()
}

fn codes(row: &CodecCaps) -> Vec<GuidanceCode> {
    row.guidance.iter().map(|g| g.code).collect()
}

fn print(r: &probe::Report) {
    for c in &r.codecs {
        eprintln!(
            "{:?} {}-bit: decode {:?} encode {:?} {:?} {:?}",
            c.codec,
            c.bit_depth.unwrap_or(0),
            c.decode,
            c.encode,
            c.backends
                .iter()
                .map(|b| (&b.name, b.direction, b.hw))
                .collect::<Vec<_>>(),
            codes(c)
        );
    }
    eprintln!(
        "encoders {:?}\nexcluded {:?}\ndropped {:?}\ntook {:?}",
        r.encoders, r.excluded, r.dropped, r.took
    );
}

/// The probe, again (up to three times, as finisherd does) while a report is provisional for a
/// timeout only (machine load).
fn capabilities() -> probe::Report {
    let mut r = probe::capabilities();
    for _ in 1..3 {
        let hung_only = r.excluded.iter().all(|x| x.reason == ExclusionReason::Hung);
        if !r.provisional || !hung_only {
            break;
        }
        eprintln!(
            "notice: provisional report (a timeout), probing again: {:?}",
            r.excluded
        );
        r = probe::capabilities();
    }
    r
}

#[test]
fn report_matches_this_machine() {
    let _h = hooks();
    let r = capabilities();
    print(&r);
    // The one exclusion a host may have: a hardware H.264 encoder MFT that does not open (#493).
    let (unopened, excluded): (Vec<_>, Vec<_>) = r.excluded.iter().partition(|e| {
        e.backend == "mf-hw" && e.codec == H264 && e.reason == ExclusionReason::OpenFailed
    });
    assert!(excluded.is_empty(), "{excluded:?}");
    if !unopened.is_empty() {
        hw_encoder_did_not_open(
            "the hardware H.264 encoder MFT did not open; the probe left it out",
        );
    }
    assert!(r.dropped.is_empty(), "{:?}", r.dropped);
    // A vendor MFT that does not open, not for a definite reason (`probe/open_failure.rs`),
    // makes the report provisional (#1018, c16833): accepted with it, nothing else does.
    assert!(!r.provisional || !unopened.is_empty(), "{r:?}");
    // The rows below are a GPU's: WARP (a GPU-less VM) decodes and encodes in software (#228).
    if mf::testing::adapters().is_empty() {
        return skip("no hardware adapter");
    }
    // H.264 decodes on Microsoft's MFT, on the GPU (DXVA), before anything else.
    let h264 = row(&r, H264, 8);
    assert_eq!(names(h264, Direction::Decode)[0], "mf-ms", "{h264:?}");
    assert_eq!(h264.decode, CapLevel::Hw);
    // Encoded on the GPU: by the vendor's MFT, else (it did not open) by Microsoft's AVC DX12
    // encoder when it is here (6E Task 33), else by Microsoft's MFT in software.
    let dx12 =
        (h264.backends.iter()).any(|b| b.name == "mf-dx12" && b.direction == Direction::Encode);
    let want = if unopened.is_empty() || dx12 {
        CapLevel::Hw
    } else {
        CapLevel::Sw
    };
    assert_eq!(h264.encode, want, "{h264:?}");
    // No guidance, unless its MFT did not open: then the GPU driver's (the probe's own row).
    if unopened.is_empty() {
        assert!(h264.guidance.is_empty(), "{h264:?}");
    } else {
        assert!(codes(h264).contains(&GuidanceCode::GpuDriver), "{h264:?}");
    }
    // HEVC with the HEVC Video Extensions (hardware through DXVA), else their guidance.
    for depth in [8, 10] {
        let hevc = row(&r, Hevc, depth);
        if mf::decodes(Hevc) {
            assert_eq!(names(hevc, Direction::Decode)[0], "mf-ms");
            assert_eq!(hevc.decode, CapLevel::Hw, "{hevc:?}");
            assert!(!codes(hevc).contains(&GuidanceCode::HevcExtensions));
        } else {
            skip("the HEVC Video Extensions are not installed");
            assert!(
                codes(hevc).contains(&GuidanceCode::HevcExtensions),
                "{hevc:?}"
            );
        }
        // HEVC is never encoded for anything shipped (no HEVC encoder is reported).
        assert_eq!(hevc.encode, CapLevel::None);
    }
    if mf::decodes(Av1) {
        assert_eq!(names(row(&r, Av1, 8), Direction::Decode)[0], "mf-ms");
        assert_eq!(row(&r, Av1, 8).decode, CapLevel::Hw);
    } else {
        skip("the AV1 Video Extension is not installed");
    }
    if mf::decodes(Vp9) {
        assert_eq!(names(row(&r, Vp9, 8), Direction::Decode)[0], "mf-ms");
    } else {
        skip("no VP9 decoder MFT");
    }
    // Microsoft's MFT is listed (tested like the hardware one: an N edition has none), with or
    // without a hardware one.
    let ms = (r.encoders.iter()).find(|e| e.backend == "mf-ms" && e.codec == H264);
    let ms = ms.expect("Microsoft's H.264 encoder MFT passed its clip");
    assert!(!ms.hw && ms.session_limit.is_some_and(|n| n >= 1), "{ms:?}");
    // The adapter's hardware encoder MFT passed its clip; its adapter is in the report.
    let hw = (r.encoders.iter()).find(|e| e.backend == "mf-hw" && e.codec == H264);
    let Some(hw) = hw else {
        if !unopened.is_empty() {
            return; // left out above, and said so
        }
        return skip("no hardware H.264 encoder MFT on this adapter");
    };
    assert!(hw.hw && hw.session_limit.is_some_and(|n| n >= 1), "{hw:?}");
    assert!(
        hw.intra_only && hw.intra_fps.is_some_and(|f| f > 0),
        "{hw:?}"
    );
    let a = hw.adapter.expect("the hardware MFT's adapter");
    let want = mf::adapter(None).unwrap().id;
    assert_eq!((a.vendor_id, a.device_id), (want.vendor_id, want.device_id));
    assert!(a.driver_major.is_some(), "{a:?}");
}

/// Probed for an adapter (the compositor's), the rows without a fixture are that adapter's DXVA
/// answers, each at its row's bit depth (AV1 10-bit asks for P010, not NV12).
#[test]
fn dxva_rows_ask_the_bound_adapter() {
    let _h = hooks();
    // The last hardware adapter (not the default one when there are two).
    let Some(&luid) = mf::testing::adapters().last() else {
        return skip("no hardware adapter");
    };
    let bound = mf::adapter(Some(luid)).unwrap();
    mf::testing::log_dxva(true);
    let r = probe::probe(&probe::backends_on(Some(bound)));
    let asked = mf::testing::log_dxva(false);
    print(&r);
    eprintln!("DXVA asked: {asked:?}");
    assert!(!asked.is_empty());
    assert!(asked.iter().all(|q| q.2 == Some(luid)), "{asked:?}");
    for (codec, depth) in [(Hevc, 10), (Av1, 10)] {
        assert!(asked.contains(&(codec, depth, Some(luid))), "{asked:?}");
    }
}

/// An N edition without the Media Feature Pack: every Media Foundation row says
/// `mediaFeaturePack`; AV1 still decodes (dav1d) and encodes (SVT-AV1); no H.264 at all.
#[test]
fn n_edition_row() {
    let _h = hooks();
    mf::testing::hide_media_foundation(true);
    let r = probe::capabilities();
    mf::testing::hide_media_foundation(false);
    print(&r);
    let h264 = row(&r, H264, 8);
    assert_eq!((h264.decode, h264.encode), (CapLevel::None, CapLevel::None));
    assert!(
        codes(h264).contains(&GuidanceCode::MediaFeaturePack),
        "{h264:?}"
    );
    for codec in [Hevc, Vp9] {
        assert!(codes(row(&r, codec, 8)).contains(&GuidanceCode::MediaFeaturePack));
    }
    assert_eq!(names(row(&r, Av1, 8), Direction::Decode), ["dav1d"]);
    let backends: Vec<_> = r.encoders.iter().map(|e| e.backend.as_str()).collect();
    assert_eq!(backends, ["svt-av1"]);
}

/// A hardware encoder MFT that stops producing output is left out of the report (`hung`), the
/// report is provisional, and Microsoft's MFT still encodes H.264.
#[test]
fn hanging_hardware_mft_left_out() {
    let _h = hooks();
    // The hardware H.264 encoder MFTs this adapter lists: the GPU vendor's and, since 6E Task
    // 33, Microsoft's AVC DX12 one.
    let listed: Vec<String> = (probe::capabilities().encoders.iter())
        .filter(|e| matches!(e.backend.as_str(), "mf-hw" | "mf-dx12"))
        .map(|e| e.backend.clone())
        .collect();
    if listed.is_empty() {
        return skip("no hardware H.264 encoder MFT on this adapter");
    }
    mf::testing::stall_hardware_encoders(true);
    let r = probe::capabilities();
    mf::testing::stall_hardware_encoders(false);
    print(&r);
    for b in &listed {
        let out = (r.excluded.iter())
            .find(|x| &x.backend == b)
            .unwrap_or_else(|| panic!("{b} left out"));
        assert_eq!(
            (out.codec, out.reason),
            (H264, ExclusionReason::Hung),
            "{b}"
        );
        assert!(!r.encoders.iter().any(|e| &e.backend == b), "{b}");
    }
    assert!(r.provisional);
    let h264 = row(&r, H264, 8);
    assert_eq!(names(h264, Direction::Encode), ["mf-ms"]);
    assert!(codes(h264).contains(&GuidanceCode::GpuDriver), "{h264:?}");
}

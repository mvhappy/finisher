//! The VideoToolbox gate (issue #228): where VideoToolbox makes no session (a confined media
//! worker in a macOS VM), it is no backend at all: it decodes and encodes nothing, an H.264
//! proxy's encoder is `CODEC_UNAVAILABLE` (not `ENCODE_FAILED`), and the probe lists it nowhere.
//! Only in a VM is a session opened to find out; a real Mac opens none and answers yes (a check
//! under load could fail for no lasting reason, #1018). Either answer is kept; a check that
//! stalls past its deadline is no; the AV1 decoder gate asks it first and, in a VM, is bounded
//! the same way. Its own test binary: the gate's answer is kept per process,
//! and this forces it.

#![cfg(target_os = "macos")]

use std::thread;
use std::time::Duration;

use fin_codecs::apple::{
    VideoToolboxBackend, VideoToolboxEncoderBackend, av1_decode_available, testing,
    videotoolbox_available,
};
use fin_codecs::{
    DecoderBackend, EncoderBackend, EncoderConfig, Gop, ProbeResult, RateControl, StreamDesc,
    open_encoder,
};
use fin_core::Rational;
use fin_media::backend::EncodePurpose;
use fin_media::{Chroma, ColourTags, Size, VideoCodec};

/// `kVTCouldNotFindVideoEncoderErr`: definite.
const NO_ENCODER: i32 = -12908;
/// `kVTVideoEncoderMalfunctionErr`: not definite (it may be the machine's load).
const MALFUNCTION: i32 = -12911;
/// The hook's forced session made.
const MADE: i32 = 1;

/// Asks the gate: its answer and the session checks the ask made.
fn ask() -> (bool, u64) {
    let before = testing::videotoolbox_session_checks();
    let yes = videotoolbox_available();
    (yes, testing::videotoolbox_session_checks() - before)
}

fn h264() -> StreamDesc {
    StreamDesc {
        codec: VideoCodec::H264,
        profile: None,
        bit_depth: 8,
        chroma: Chroma::Yuv420,
    }
}

fn proxy_config() -> EncoderConfig {
    EncoderConfig {
        codec: VideoCodec::H264,
        profile: None,
        size: Size::new(320, 180),
        rate: Rational::from_int(30),
        gop: Gop {
            key_every_frames: 30,
            closed: true,
            intra_only: false,
            b_frames: false,
        },
        rc: RateControl::Crf(38),
        purpose: EncodePurpose::Proxy,
        adapter: None,
        preset: None,
        threads: 1,
        colour: ColourTags::BT709,
    }
}

#[test]
fn a_videotoolbox_that_makes_no_session_is_no_backend() {
    assert!(
        testing::fail_videotoolbox_session_probe(MALFUNCTION),
        "the gate was asked first"
    );
    testing::fake_vm(false);
    let real_vm = testing::in_vm() == Some(true);
    if !real_vm {
        // A real Mac: no session check, even one that would fail; yes, kept.
        assert_eq!(ask(), (true, 0));
        assert_eq!(testing::videotoolbox_gate_kept(), Some(true));
        assert_eq!(ask(), (true, 0));
        assert!(VideoToolboxBackend.decodes(&h264()));
        assert!(VideoToolboxEncoderBackend.encodes(VideoCodec::H264, None));
        assert_eq!(ask().1, 0);
    }

    // In a VM, a definite "no encoder": one check, kept; VideoToolbox is no backend.
    testing::forget_videotoolbox_gate();
    testing::fake_vm(true);
    assert!(testing::fail_videotoolbox_session_probe(NO_ENCODER));
    assert_eq!(ask(), (false, 1));
    assert_eq!(testing::videotoolbox_gate_kept(), Some(false));
    assert!(!testing::fail_videotoolbox_session_probe(0));
    assert_eq!(ask(), (false, 0));
    assert!(!VideoToolboxBackend.decodes(&h264()));
    assert!(!VideoToolboxEncoderBackend.encodes(VideoCodec::H264, None));
    let p = ProbeResult::platform();
    assert!(p.decoder_candidates(&h264(), None).is_empty());
    assert!(
        p.encoder_candidates(VideoCodec::H264, None, None)
            .is_empty()
    );
    let e = open_encoder(&proxy_config(), &p)
        .err()
        .expect("no H.264 encoder");
    assert_eq!(e.code, "CODEC_UNAVAILABLE", "{e:?}");
    let report = fin_codecs::probe::capabilities();
    for listed in [
        serde_json::to_string(&report.codecs).unwrap(),
        serde_json::to_string(&report.encoders).unwrap(),
        serde_json::to_string(&report.excluded).unwrap(),
        serde_json::to_string(&report.dropped).unwrap(),
    ] {
        assert!(!listed.contains("\"videotoolbox\""), "{listed}");
    }

    // In a VM (not a supported host), any failure twice is no, kept.
    testing::forget_videotoolbox_gate();
    assert!(testing::fail_videotoolbox_session_probe(MALFUNCTION));
    assert_eq!(ask(), (false, 2));
    assert_eq!(testing::videotoolbox_gate_kept(), Some(false));
    assert_eq!(ask(), (false, 0));

    // In a VM, a session made is yes after one check, kept.
    testing::forget_videotoolbox_gate();
    assert!(testing::fail_videotoolbox_session_probe(MADE));
    assert_eq!(ask(), (true, 1));
    assert_eq!(testing::videotoolbox_gate_kept(), Some(true));
    assert_eq!(ask(), (true, 0));

    // In a VM, the real check: kept either way (on a Mac, a session, after at most one
    // passing failure).
    testing::forget_videotoolbox_gate();
    assert!(testing::fail_videotoolbox_session_probe(0));
    let (yes, checks) = ask();
    assert!((1..=2).contains(&checks), "{checks}");
    if !real_vm {
        assert!(yes, "a real Mac makes the gate's session");
        assert!(VideoToolboxBackend.decodes(&h264()));
        assert!(VideoToolboxEncoderBackend.encodes(VideoCodec::H264, None));
    }
    assert_eq!(testing::videotoolbox_gate_kept(), Some(yes));
    assert_eq!(ask().1, 0);

    // In a VM, a check that stalls (a wedged codec service) is no at its deadline, kept, and
    // never tried again; concurrent first askers make that one check between them. The stall is
    // a latch the test holds and the deadline is zero, so nothing here waits on the clock.
    testing::forget_videotoolbox_gate();
    assert!(testing::fail_videotoolbox_session_probe(MALFUNCTION));
    testing::set_videotoolbox_gate_deadline(Some(Duration::ZERO));
    let release = testing::stall_videotoolbox_session_probe();
    let before = testing::videotoolbox_session_checks();
    let answers: Vec<bool> = thread::scope(|s| {
        let askers: Vec<_> = (0..4).map(|_| s.spawn(videotoolbox_available)).collect();
        askers.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert_eq!(answers, [false; 4]);
    assert_eq!(testing::videotoolbox_session_checks() - before, 1);
    assert_eq!(testing::videotoolbox_gate_kept(), Some(false));
    assert_eq!(ask(), (false, 0));
    assert!(!VideoToolboxEncoderBackend.encodes(VideoCodec::H264, None));
    drop(release);

    // The AV1 decoder gate asks the VideoToolbox gate first: its no tries no AV1 session.
    testing::forget_av1_gate();
    let av1_before = testing::av1_session_checks();
    assert!(!av1_decode_available());
    assert_eq!(testing::av1_session_checks(), av1_before);
    assert_eq!(testing::av1_gate_kept(), Some(false));

    // In a VM where VideoToolbox makes sessions, an AV1 session check that stalls is no at the
    // same deadline, kept (a machine without AV1 hardware decode never checks).
    testing::forget_videotoolbox_gate();
    assert!(testing::fail_videotoolbox_session_probe(MADE));
    testing::set_videotoolbox_gate_deadline(None);
    assert_eq!(ask(), (true, 1));
    testing::forget_av1_gate();
    if testing::av1_hardware_decode() {
        testing::set_videotoolbox_gate_deadline(Some(Duration::ZERO));
        let release = testing::stall_videotoolbox_session_probe();
        assert!(!av1_decode_available());
        assert_eq!(testing::av1_gate_kept(), Some(false));
        assert!(!av1_decode_available());
        drop(release);
    }
    testing::set_videotoolbox_gate_deadline(None);
}

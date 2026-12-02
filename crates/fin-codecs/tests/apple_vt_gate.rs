//! The VideoToolbox gate (issue #228): where VideoToolbox makes no session (a confined media
//! worker in a macOS VM), it is no backend at all: it decodes and encodes nothing, an H.264
//! proxy's encoder is `CODEC_UNAVAILABLE` (not `ENCODE_FAILED`), and the probe lists it nowhere.
//! Only a definite answer is kept; on a real Mac a failure that may be the machine's load
//! answers yes that time (#1018). Its own test binary: the gate's answer is kept per process,
//! and this forces it.

#![cfg(target_os = "macos")]

use fin_codecs::apple::{
    VideoToolboxBackend, VideoToolboxEncoderBackend, testing, videotoolbox_available,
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
        // A real Mac: a failure that is not definite is tried once more, answers yes this time
        // and is not kept (the probe's clip and the job's open meet it: #1018).
        assert_eq!(ask(), (true, 2));
        assert_eq!(testing::videotoolbox_gate_kept(), None);
        assert_eq!(ask(), (true, 2));
    }

    // A definite "no encoder": one check, kept; VideoToolbox is no backend.
    testing::forget_videotoolbox_gate();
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

    // In a VM (not a supported host), any failure twice is kept.
    testing::forget_videotoolbox_gate();
    testing::fake_vm(true);
    assert!(testing::fail_videotoolbox_session_probe(MALFUNCTION));
    assert_eq!(ask(), (false, 2));
    assert_eq!(testing::videotoolbox_gate_kept(), Some(false));
    assert_eq!(ask(), (false, 0));

    // The real check: kept either way (a session on a real Mac).
    testing::fake_vm(false);
    testing::forget_videotoolbox_gate();
    assert!(testing::fail_videotoolbox_session_probe(0));
    let (yes, checks) = ask();
    assert!(checks >= 1);
    if !real_vm {
        assert_eq!(
            (yes, checks),
            (true, 1),
            "a real Mac makes the gate's session"
        );
        assert_eq!(testing::videotoolbox_gate_kept(), Some(true));
        assert!(VideoToolboxBackend.decodes(&h264()));
        assert!(VideoToolboxEncoderBackend.encodes(VideoCodec::H264, None));
    }
    assert_eq!(ask().1, 0, "{:?}", testing::videotoolbox_gate_kept());
}

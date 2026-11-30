//! The VideoToolbox AV1 gate's false path (issue #228): a machine that says it decodes AV1 in
//! hardware but makes no session (a macOS VM on an M3 or later) routes AV1 to dav1d, and the
//! probe's answer agrees. Its own test binary: the gate is asked once per process, so the
//! failure is forced before anything asks.

#![cfg(target_os = "macos")]

use std::io::Cursor;

use fin_codecs::apple::{VideoToolboxBackend, av1_decode_available, hardware_decode, testing};
use fin_codecs::fixture::{ClipSpec, pattern_clip};
use fin_codecs::{DecoderBackend, DecoderConfig, ProbeResult, StreamDesc, open_decoder};
use fin_container::{Demuxer, Limits};
use fin_media::jobs::Profile;
use fin_media::{Chroma, VideoCodec};

#[test]
fn a_session_that_does_not_open_sends_av1_to_dav1d() {
    assert!(
        testing::fail_av1_session_probe(-12906),
        "the gate was asked first"
    );
    assert!(!av1_decode_available());
    assert!(!hardware_decode(VideoCodec::Av1, None));
    assert!(!hardware_decode(VideoCodec::Av1, Some(Profile::Main)));

    let s = StreamDesc {
        codec: VideoCodec::Av1,
        profile: Some(Profile::Main),
        bit_depth: 8,
        chroma: Chroma::Yuv420,
    };
    assert!(!VideoToolboxBackend.decodes(&s));
    let p = ProbeResult::platform();
    let first = p.decoder_candidates(&s, None).into_iter().next().unwrap();
    assert_eq!(first.entry().name, "dav1d");

    let file = pattern_clip(&ClipSpec {
        frames: 2,
        ..ClipSpec::default()
    })
    .unwrap();
    let d = Demuxer::open(Cursor::new(file), &Limits::default()).unwrap();
    let t = d.video().cloned().unwrap();
    let dec = open_decoder(&DecoderConfig::new(&t), &p).unwrap();
    assert_eq!(dec.backend().0, "dav1d");
}

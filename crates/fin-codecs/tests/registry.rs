//! Backend choice under the encoder policy and `ENCODER_HUNG` (plan 6B-1 Task 3), with fakes.

use std::io::Cursor;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use fin_codecs::fixture::{ClipSpec, encode_all, fixture_config, pattern_clip};
use fin_codecs::testing::fake::{
    DecodeBehaviour, EncodeBehaviour, FakeDecoderBackend, FakeEncoderBackend,
};
use fin_codecs::{
    AdapterBinding, DecoderBackend, DecoderConfig, EncoderBackend, EncoderSession, FallbackNote,
    FallbackReason, HUNG_FRAMES, Output, ProbeResult, RawFrame, StreamDesc, open_decoder,
    open_encoder,
};
use fin_container::{Demuxer, Limits};
use fin_core::CoreError;
use fin_media::backend::EncodePurpose;
use fin_media::jobs::{CapLevel, Profile};
use fin_media::{Chroma, Size, VideoCodec};

use VideoCodec::{Av1, H264, Hevc};

/// Short enough for tests, long enough for a loaded CI machine's scheduler.
const DEADLINE: Duration = Duration::from_secs(1);

fn probe(dec: Vec<Arc<dyn DecoderBackend>>, enc: Vec<Arc<dyn EncoderBackend>>) -> ProbeResult {
    ProbeResult::new(dec, enc)
}

fn av1_track() -> fin_container::VideoTrack {
    let clip = pattern_clip(&ClipSpec {
        frames: 3,
        ..ClipSpec::default()
    })
    .unwrap();
    Demuxer::open(Cursor::new(clip), &Limits::default())
        .unwrap()
        .video()
        .cloned()
        .unwrap()
}

fn stream(codec: VideoCodec, bit_depth: u8) -> StreamDesc {
    StreamDesc {
        codec,
        profile: None,
        bit_depth,
        chroma: Chroma::Yuv420,
    }
}

fn cfg(codec: VideoCodec, purpose: EncodePurpose) -> fin_codecs::EncoderConfig {
    let mut c = fixture_config(
        &ClipSpec {
            size: Size::new(64, 64),
            ..ClipSpec::default()
        },
        codec,
    );
    c.purpose = purpose;
    c
}

fn frame() -> RawFrame {
    RawFrame::i420(
        Size::new(64, 64),
        vec![16; 64 * 64],
        vec![128; 32 * 32],
        vec![128; 32 * 32],
    )
}

/// Encodes `n` frames and returns the pts of the packets in order.
fn run(enc: &mut EncoderSession, n: u32) -> Result<Vec<i64>, CoreError> {
    let packets = encode_all(enc, n, |_| frame())?;
    for p in &packets {
        assert_eq!(
            p.data,
            p.pts.to_le_bytes(),
            "a packet carries its frame's pts"
        );
    }
    Ok(packets.iter().map(|p| p.pts).collect())
}

#[test]
fn open_decoder_prefers_os_then_software() {
    let track = av1_track();
    let vt = FakeDecoderBackend::new("videotoolbox", true, &[Av1, H264]).arc();
    let hw = FakeDecoderBackend::new("mf-hw", true, &[Av1]).arc();
    let sw = FakeDecoderBackend::new("dav1d", false, &[Av1])
        .max_depth(12)
        .arc();
    let p = probe(vec![sw.clone(), hw.clone(), vt.clone()], vec![]);
    let names = |s: &StreamDesc| -> Vec<&str> {
        p.decoder_candidates(s, None)
            .iter()
            .map(|d| d.entry().name)
            .collect()
    };
    assert_eq!(names(&stream(Av1, 8)), ["videotoolbox", "mf-hw", "dav1d"]);
    // A depth the hardware fakes do not decode falls to software.
    assert_eq!(names(&stream(Av1, 12)), ["dav1d"]);
    let dec = open_decoder(&DecoderConfig::new(&track), &p).unwrap();
    assert_eq!(dec.backend().0, "videotoolbox");
    assert_eq!(vt.opened.load(Ordering::SeqCst), 1);

    // One that fails to open gives way to the next.
    let broken = FakeDecoderBackend::new("videotoolbox", true, &[Av1])
        .behaving(DecodeBehaviour::FailOpen)
        .arc();
    let p = probe(vec![sw.clone(), broken], vec![]);
    let dec = open_decoder(&DecoderConfig::new(&track), &p).unwrap();
    assert_eq!(dec.backend().0, "dav1d");

    // Nothing decodes it: CODEC_UNAVAILABLE.
    let p = probe(
        vec![FakeDecoderBackend::new("mf-ms", false, &[H264]).arc()],
        vec![],
    );
    let e = open_decoder(&DecoderConfig::new(&track), &p).err().unwrap();
    assert_eq!(e.code, "CODEC_UNAVAILABLE");
    assert_eq!(e.details["codec"], "av1");
}

#[test]
fn software_only_decodes_the_6a_way() {
    let track = av1_track();
    let dec = open_decoder(&DecoderConfig::new(&track), &ProbeResult::software_only()).unwrap();
    assert_eq!(dec.backend().0, "dav1d");
    // The probe's report of the software pair (`media.capabilities` v2, Task 8).
    let caps = fin_codecs::probe::probe(&ProbeResult::software_only());
    for row in caps.codecs.iter().filter(|c| c.codec == Av1) {
        assert_eq!((row.decode, row.encode), (CapLevel::Sw, CapLevel::Sw));
        let names: Vec<_> = row.backends.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["dav1d", "svt-av1"]);
    }
    for c in [H264, Hevc, VideoCodec::Vp9, VideoCodec::ProRes] {
        for row in caps.codecs.iter().filter(|r| r.codec == c) {
            assert_eq!(
                (row.decode, row.encode),
                (CapLevel::None, CapLevel::None),
                "{c:?}"
            );
            assert!(row.backends.is_empty());
        }
    }
    let e = open_encoder(
        &cfg(H264, EncodePurpose::Proxy),
        &ProbeResult::software_only(),
    )
    .err()
    .unwrap();
    assert_eq!(
        (e.code.as_str(), &e.details["direction"]),
        ("CODEC_UNAVAILABLE", &"encode".into())
    );
}

/// A matte skips a gpu encoder; an export or a QA render may take one (OD4, 6E Task 31: the
/// worker narrows the backends to the qualified ones before `open_encoder`).
#[test]
fn gpu_candidate_skipped_for_matte() {
    let gpu = FakeEncoderBackend::new("mf-hw", true, &[H264]).arc();
    let ms = FakeEncoderBackend::new("mf-ms", false, &[H264]).arc();
    let p = probe(vec![], vec![ms.clone(), gpu.clone()]);
    let s = open_encoder(&cfg(H264, EncodePurpose::Matte), &p).unwrap();
    assert_eq!(s.entry().name, "mf-ms");
    drop(s);
    for purpose in [EncodePurpose::Export, EncodePurpose::QaRender] {
        let s = open_encoder(&cfg(H264, purpose), &p).unwrap();
        assert_eq!(s.entry().name, "mf-hw", "{purpose:?}");
    }
    let opened = gpu.opened.load(Ordering::SeqCst);
    // A proxy takes the hardware encoder first, gpu class included (F3).
    let s = open_encoder(&cfg(H264, EncodePurpose::Proxy), &p).unwrap();
    assert_eq!((s.entry().name, s.hw()), ("mf-hw", true));
    assert_eq!(gpu.opened.load(Ordering::SeqCst), opened + 1);

    // Only a gpu encoder: a matte is refused with the policy's reason.
    let p = probe(vec![], vec![gpu]);
    let e = open_encoder(&cfg(H264, EncodePurpose::Matte), &p)
        .err()
        .unwrap();
    assert_eq!(e.code, "CODEC_UNAVAILABLE");
    assert_eq!(e.details["reason"], "gpuForDistributed");
    assert_eq!(e.details["backend"], "mf-hw");
}

#[test]
fn hevc_encoder_refused_outside_test_fixture() {
    let vt = FakeEncoderBackend::new("videotoolbox", true, &[H264, Hevc]).arc();
    let p = probe(vec![], vec![vt]);
    for purpose in [EncodePurpose::Proxy, EncodePurpose::Export] {
        let e = open_encoder(&cfg(Hevc, purpose), &p).err().unwrap();
        assert_eq!(e.details["reason"], "hevcBuiltIn", "{purpose:?}");
    }
    let s = open_encoder(&cfg(Hevc, EncodePurpose::TestFixture), &p).unwrap();
    assert_eq!(s.entry().name, "videotoolbox");
    // HEVC is not on mf-ms's row of the backend table: it is never a candidate.
    let ms = FakeEncoderBackend::new("mf-ms", false, &[Hevc]).arc();
    let e = open_encoder(
        &cfg(Hevc, EncodePurpose::TestFixture),
        &probe(vec![], vec![ms]),
    )
    .err()
    .unwrap();
    assert_eq!(e.code, "CODEC_UNAVAILABLE");
}

#[test]
fn profile_reaches_the_candidates() {
    let p = ProbeResult::software_only();
    assert_eq!(
        p.encoder_candidates(Av1, Some(Profile::Main), None).len(),
        1
    );
    assert!(
        p.encoder_candidates(Av1, Some(Profile::High), None)
            .is_empty()
    );
}

fn hanging_pair(first: EncodeBehaviour) -> ProbeResult {
    let hw = FakeEncoderBackend::new("mf-hw", true, &[H264])
        .behaving(first)
        .arc();
    let ms = FakeEncoderBackend::new("mf-ms", false, &[H264]).arc();
    probe(vec![], vec![hw, ms])
}

#[test]
fn hung_encoder_falls_back() {
    for first in [
        EncodeBehaviour::HangAfter(3),
        EncodeBehaviour::StallAfter(3),
    ] {
        let p = hanging_pair(first);
        let mut s = open_encoder(&cfg(H264, EncodePurpose::Proxy), &p)
            .unwrap()
            .with_hang_deadline(DEADLINE);
        let t = Instant::now();
        let got = run(&mut s, 10).unwrap();
        assert_eq!(
            got,
            (0..10).collect::<Vec<_>>(),
            "{first:?}: every frame, in order"
        );
        assert_eq!(s.entry().name, "mf-ms");
        assert_eq!(
            s.fell_back(),
            [FallbackNote {
                from: "mf-hw",
                to: "mf-ms",
                reason: FallbackReason::Hung
            }],
            "{first:?}"
        );
        // After `End`, `End` again: never a hang on an idle encoder.
        std::thread::sleep(DEADLINE + Duration::from_millis(200));
        assert_eq!(s.receive().unwrap(), Output::End);
        assert!(matches!(
            s.config().unwrap(),
            fin_container::CodecConfig::Other { .. }
        ));
        assert!(
            t.elapsed() < Duration::from_secs(5),
            "{first:?}: {:?}",
            t.elapsed()
        );
    }
}

#[test]
fn two_hangs_fail_with_encoder_hung() {
    let a = FakeEncoderBackend::new("mf-hw", true, &[H264])
        .behaving(EncodeBehaviour::HangAfter(2))
        .arc();
    let b = FakeEncoderBackend::new("videotoolbox", true, &[H264])
        .behaving(EncodeBehaviour::StallAfter(1))
        .arc();
    let c = FakeEncoderBackend::new("mf-ms", false, &[H264]).arc();
    let p = probe(vec![], vec![a, b, c.clone()]);
    let mut s = open_encoder(&cfg(H264, EncodePurpose::Proxy), &p)
        .unwrap()
        .with_hang_deadline(DEADLINE);
    let e = run(&mut s, 6).unwrap_err();
    assert_eq!(e.code, "ENCODER_HUNG");
    // Hardware first, then by class: videotoolbox (os) stalls, then mf-hw (gpu) hangs.
    assert_eq!(e.details["backend"], "mf-hw");
    assert!(e.details["adapter"].is_null());
    assert_eq!(
        c.opened.load(Ordering::SeqCst),
        0,
        "no third encoder after two hangs"
    );
}

#[test]
fn a_hang_with_no_candidate_left_is_encoder_hung() {
    let a = FakeEncoderBackend::new("mf-hw", true, &[H264])
        .behaving(EncodeBehaviour::HangAfter(1))
        .arc();
    let mut s = open_encoder(&cfg(H264, EncodePurpose::Proxy), &probe(vec![], vec![a]))
        .unwrap()
        .with_hang_deadline(DEADLINE);
    assert_eq!(run(&mut s, 4).unwrap_err().code, "ENCODER_HUNG");
}

/// #1016: a test fixture made by software encoders only is not under `ENCODER_HUNG`'s clock: a
/// call that outlasts the deadline (a starved host, a cold start) is waited on, never a hang.
/// The same encoder for a proxy is hung at that deadline, and a fixture that a hardware
/// encoder may make keeps the watchdog.
#[test]
fn a_software_fixture_waits_on_a_slow_encoder() {
    // 1000 fps: the config's deadline is its 2 s floor; each call takes longer.
    let at = |purpose| {
        let mut c = cfg(H264, purpose);
        c.rate = fin_core::Rational::from_int(1000);
        c
    };
    assert_eq!(
        at(EncodePurpose::Proxy).hang_deadline(),
        Duration::from_secs(2)
    );
    let slow = |ms| {
        FakeEncoderBackend::new("mf-ms", false, &[H264])
            .behaving(EncodeBehaviour::Slow(ms))
            .arc()
    };
    let mut s = open_encoder(
        &at(EncodePurpose::TestFixture),
        &probe(vec![], vec![slow(2_300)]),
    )
    .unwrap();
    assert_eq!(run(&mut s, 2).unwrap(), [0, 1]);
    assert!(s.fell_back().is_empty());
    s.close();

    // Far past the deadline, so the session sees the call still running whenever it looks; the
    // abandoned thread sleeps on, detached, as a hung one does.
    let mut s = open_encoder(
        &at(EncodePurpose::Proxy),
        &probe(vec![], vec![slow(600_000)]),
    )
    .unwrap();
    assert_eq!(run(&mut s, 2).unwrap_err().code, "ENCODER_HUNG");

    // A hardware candidate: the fixture is watched, and its hang falls back as a proxy's does.
    let hw = FakeEncoderBackend::new("mf-hw", true, &[H264])
        .behaving(EncodeBehaviour::HangAfter(1))
        .arc();
    let ms = FakeEncoderBackend::new("mf-ms", false, &[H264]).arc();
    let mut s = open_encoder(
        &at(EncodePurpose::TestFixture),
        &probe(vec![], vec![hw, ms]),
    )
    .unwrap();
    assert_eq!(run(&mut s, 3).unwrap(), [0, 1, 2]);
    assert_eq!(s.fell_back()[0].reason, FallbackReason::Hung);
}

#[test]
fn an_encoder_that_fails_to_open_gives_way() {
    let a = FakeEncoderBackend::new("mf-hw", true, &[H264])
        .behaving(EncodeBehaviour::FailOpen)
        .arc();
    let b = FakeEncoderBackend::new("mf-ms", false, &[H264]).arc();
    let mut s = open_encoder(&cfg(H264, EncodePurpose::Proxy), &probe(vec![], vec![a, b])).unwrap();
    assert_eq!(run(&mut s, 3).unwrap(), [0, 1, 2]);
    assert_eq!(s.fell_back()[0].reason, FallbackReason::OpenFailed);
    assert_eq!(
        (s.fell_back()[0].from, s.fell_back()[0].to),
        ("mf-hw", "mf-ms")
    );
}

#[test]
fn svt_through_the_registry_keeps_its_config() {
    let spec = ClipSpec {
        frames: 4,
        size: Size::new(64, 64),
        ..ClipSpec::default()
    };
    let mut s = open_encoder(&fixture_config(&spec, Av1), &ProbeResult::software_only()).unwrap();
    assert_eq!((s.entry().name, s.hw()), ("svt-av1", false));
    let packets = encode_all(&mut s, 4, |_| frame()).unwrap();
    assert_eq!(packets.len(), 4);
    assert!(packets[0].keyframe);
    assert!(matches!(
        s.config().unwrap(),
        fin_container::CodecConfig::Av1 { .. }
    ));
}

#[test]
fn an_encoder_holding_too_many_frames_is_hung() {
    let p = hanging_pair(EncodeBehaviour::StallAfter(0));
    let mut s = open_encoder(&cfg(H264, EncodePurpose::Proxy), &p)
        .unwrap()
        .with_hang_deadline(DEADLINE);
    let n = HUNG_FRAMES + 5;
    assert_eq!(run(&mut s, n).unwrap(), (0..n as i64).collect::<Vec<_>>());
    assert_eq!(s.fell_back()[0].reason, FallbackReason::Hung);
}

#[test]
fn a_session_bound_to_an_adapter_takes_only_backends_on_it() {
    struct On(FakeEncoderBackend, AdapterBinding);
    impl EncoderBackend for On {
        fn entry(&self) -> &'static fin_media::backend::BackendEntry {
            self.0.entry()
        }
        fn hw(&self) -> bool {
            true
        }
        fn adapter(&self) -> Option<AdapterBinding> {
            Some(self.1)
        }
        fn encodes(&self, c: VideoCodec, p: Option<Profile>) -> bool {
            self.0.encodes(c, p)
        }
        fn open(
            &self,
            c: &fin_codecs::EncoderConfig,
            t: fin_codecs::OpenToken,
        ) -> Result<Box<dyn fin_codecs::VideoEncoder>, CoreError> {
            self.0.open(c, t)
        }
    }
    let gpu = |luid| AdapterBinding {
        id: fin_media::jobs::AdapterId {
            vendor_id: 0x1002,
            device_id: 1,
            driver_major: None,
        },
        luid: Some(luid),
    };
    let other = Arc::new(On(FakeEncoderBackend::new("mf-hw", true, &[H264]), gpu(7)));
    let ms = FakeEncoderBackend::new("mf-ms", false, &[H264]).arc();
    let p = probe(vec![], vec![other, ms]);
    let mut c = cfg(H264, EncodePurpose::Proxy);
    c.adapter = Some(gpu(9));
    assert_eq!(open_encoder(&c, &p).unwrap().entry().name, "mf-ms");
    c.adapter = Some(gpu(7));
    assert_eq!(open_encoder(&c, &p).unwrap().entry().name, "mf-hw");
}

/// A session's `hw` is what the open encoder reported (VideoToolbox can fall back to software),
/// not its backend's preference; the backend's still orders the candidates and stands when the
/// encoder says nothing.
#[test]
fn session_hw_is_what_the_encoder_reported() {
    let soft = FakeEncoderBackend::new("mf-hw", true, &[H264])
        .reporting_hw(Some(false))
        .arc();
    let s = open_encoder(&cfg(H264, EncodePurpose::Proxy), &probe(vec![], vec![soft])).unwrap();
    assert_eq!((s.entry().name, s.hw()), ("mf-hw", false));
    assert_eq!(s.hw_reported(), Some(false));
    let silent = FakeEncoderBackend::new("mf-hw", true, &[H264])
        .reporting_hw(None)
        .arc();
    let s = open_encoder(
        &cfg(H264, EncodePurpose::Proxy),
        &probe(vec![], vec![silent]),
    )
    .unwrap();
    assert!(s.hw());
    assert_eq!(s.hw_reported(), None, "it said nothing");
}

/// B-frames only for test fixtures (Decision 8: proxies and exports seek frame-accurately):
/// any other purpose is a typed refusal before an encoder is opened.
#[test]
fn b_frames_only_for_test_fixtures() {
    let fake = FakeEncoderBackend::new("mf-ms", false, &[H264]).arc();
    let p = probe(vec![], vec![fake.clone()]);
    for purpose in [
        EncodePurpose::Export,
        EncodePurpose::QaRender,
        EncodePurpose::Matte,
        EncodePurpose::Proxy,
    ] {
        let mut c = cfg(H264, purpose);
        c.gop.b_frames = true;
        let e = open_encoder(&c, &p).err().expect("refused");
        assert_eq!(
            (e.code.as_str(), &e.details["reason"]),
            ("ENCODE_FAILED", &"bFrames".into()),
            "{purpose:?}"
        );
        assert_eq!(e.details["purpose"], serde_json::json!(purpose));
    }
    assert_eq!(fake.opened.load(Ordering::SeqCst), 0, "nothing opened");
    let mut c = cfg(H264, EncodePurpose::TestFixture);
    c.gop.b_frames = true;
    assert!(open_encoder(&c, &p).is_ok());
}

#[test]
fn avoided_backends_are_never_candidates() {
    use fin_media::jobs::{BackendAvoid, BackendRef};
    // The report dropped VideoToolbox's AV1 decoder and left `mf-ms`'s H.264 encoder out: a job
    // handed that avoid set opens the rest only, whatever class it prefers (review round 2, 3).
    let vt = FakeDecoderBackend::new("videotoolbox", true, &[Av1, H264]).arc();
    let caps = probe(
        vec![vt, Arc::new(fin_codecs::av1::Dav1dBackend)],
        vec![
            FakeEncoderBackend::new("mf-hw", true, &[H264]).arc(),
            FakeEncoderBackend::new("mf-ms", true, &[H264]).arc(),
        ],
    );
    let r = |backend: &str, codec| BackendRef {
        backend: backend.into(),
        codec,
    };
    let avoid = BackendAvoid {
        decoders: vec![r("videotoolbox", Av1)],
        encoders: vec![r("mf-ms", H264)],
    };
    let s = |codec| StreamDesc {
        codec,
        profile: None,
        bit_depth: 8,
        chroma: Chroma::Yuv420,
    };
    let decoders = |p: &ProbeResult, codec| -> Vec<&'static str> {
        (p.decoder_candidates(&s(codec), None).iter())
            .map(|d| d.entry().name)
            .collect()
    };
    let encoders = |p: &ProbeResult| -> Vec<&'static str> {
        (p.encoder_candidates(H264, None, None).iter())
            .map(|e| e.entry().name)
            .collect()
    };
    assert_eq!(decoders(&caps, Av1), ["videotoolbox", "dav1d"]);
    let avoiding = caps.avoiding(&avoid);
    assert_eq!(decoders(&avoiding, Av1), ["dav1d"]);
    // Another codec of the same decoder is not avoided.
    assert_eq!(decoders(&avoiding, H264), ["videotoolbox"]);
    let preferring = avoiding.preferring(fin_media::backend::VendorClass::Os);
    assert_eq!(decoders(&preferring, Av1), ["dav1d"]);
    assert_eq!(encoders(&caps), ["mf-ms", "mf-hw"]);
    assert_eq!(encoders(&avoiding), ["mf-hw"]);
    // `open_encoder` takes its candidates from the same list.
    let session = open_encoder(&cfg(H264, EncodePurpose::Proxy), &avoiding).unwrap();
    assert_eq!(session.entry().name, "mf-hw");
    // Every decoder of a codec avoided: nothing decodes it (`CODEC_UNAVAILABLE`).
    let none = avoiding.avoiding(&BackendAvoid {
        decoders: vec![r("videotoolbox", Av1), r("dav1d", Av1)],
        encoders: vec![],
    });
    assert!(decoders(&none, Av1).is_empty());
}

/// 6E Batch J review: `mapping_encoders` replaces each encoder by what the map makes of it and
/// drops those it gives `None` for, keeping the adapter; a backend has no software-held mode
/// unless it says so.
#[test]
fn mapping_encoders_replaces_and_drops() {
    let vt = FakeEncoderBackend::new("videotoolbox", true, &[H264])
        .held_to_software()
        .arc();
    let ms = FakeEncoderBackend::new("mf-ms", false, &[H264]).arc();
    let hw = FakeEncoderBackend::new("mf-hw", true, &[H264]).arc();
    assert!(ms.software().is_none() && hw.software().is_none());
    let caps = probe(vec![], vec![vt, ms, hw]).on_adapter(None);
    let mapped = caps.mapping_encoders(|e| match e.entry().name {
        "videotoolbox" => e.software(),
        "mf-hw" => None,
        _ => Some(e.clone()),
    });
    let got: Vec<_> = (mapped.encoders().iter())
        .map(|e| (e.entry().name, e.hw()))
        .collect();
    assert_eq!(got, [("videotoolbox", false), ("mf-ms", false)]);
    assert_eq!(caps.encoders().len(), 3, "the original is unchanged");
}

/// #982: a fixture encoder is not under test, so a call that runs past the proxy deadline (a
/// loaded host) still builds the fixture; the product purposes keep their deadlines.
#[test]
fn a_slow_fixture_encoder_is_not_hung() {
    let c = cfg(H264, EncodePurpose::TestFixture);
    let proxy = cfg(H264, EncodePurpose::Proxy).hang_deadline();
    assert_eq!(proxy, Duration::from_secs(4), "120 frames at 30 fps");
    // One call that takes longer than a proxy encoder may.
    let slow_ms = u32::try_from(proxy.as_millis()).unwrap() + 500;
    let only = FakeEncoderBackend::new("mf-ms", false, &[H264])
        .behaving(EncodeBehaviour::Slow(slow_ms))
        .arc();
    let mut s = open_encoder(&c, &probe(vec![], vec![only])).unwrap();
    assert_eq!(run(&mut s, 1).unwrap(), [0]);
    assert!(s.fell_back().is_empty());
    assert_eq!(c.hang_deadline(), fin_codecs::FIXTURE_HANG_DEADLINE);
}

/// #982: the product's watchdog still fires at its own limit. A proxy encoder that hangs, in a
/// process with no scale registered (as a release worker without a test variable), is
/// `ENCODER_HUNG`, and not before `EncoderConfig::hang_deadline` (2 s at 1000 fps).
#[test]
fn the_watchdog_fires_at_the_unscaled_proxy_deadline() {
    assert_eq!(fin_codecs::hang_scale(), 1);
    let mut c = cfg(H264, EncodePurpose::Proxy);
    c.rate = fin_core::Rational::from_int(1000);
    let deadline = c.hang_deadline();
    assert_eq!(deadline, Duration::from_secs(2));
    let hangs = FakeEncoderBackend::new("mf-ms", false, &[H264])
        .behaving(EncodeBehaviour::HangAfter(1))
        .arc();
    let mut s = open_encoder(&c, &probe(vec![], vec![hangs])).unwrap();
    let t = Instant::now();
    let e = run(&mut s, 4).unwrap_err();
    assert_eq!(e.code, "ENCODER_HUNG");
    assert!(t.elapsed() >= deadline, "{:?}", t.elapsed());
}

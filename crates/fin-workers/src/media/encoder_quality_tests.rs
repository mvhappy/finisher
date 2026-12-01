//! The quality check's verdict on fake round trips (6E Task 30: Linux has no hardware encoder),
//! and one real round trip through `open_encoder` with `Qualify` (SVT-AV1 and dav1d).

use super::*;
use fin_media::backend::VendorClass;
use fin_media::jobs::BackendRef;

/// A small spec for the fakes and the real trip (the T5 one is 1080p and 60 frames).
const SMALL: Spec = Spec {
    size: Size::new(480, 270),
    frames: 12,
    fps: 30,
    bps: 8_000_000,
    key_every: 6,
};

/// What a fake does to the frames it is given.
#[derive(Clone, Copy)]
enum Fake {
    /// Every frame back as sent, keyframes where asked.
    PassThrough,
    /// Every frame at half the width and height, scaled back up (nearest), so it reads back at
    /// the right size but blurred.
    HalfResolution,
    /// Frame `n` never comes back.
    Drops(usize),
    /// No keyframe but the first.
    OneKeyframe,
    /// The stream is over the cap.
    TooBig,
    /// The encoder hung.
    Hangs,
}

impl Coder for Fake {
    fn round_trip(&self, spec: &Spec, frames: &[RawFrame]) -> Result<Trip, TripError> {
        if let Fake::Hangs = self {
            return Err(TripError::Encode("ENCODER_HUNG".into()));
        }
        let mut decoded: Vec<Nv12> = frames.iter().map(Nv12::of).collect();
        let mut keyframes: Vec<bool> = (0..frames.len())
            .map(|i| (i as u32).is_multiple_of(spec.key_every))
            .collect();
        let mut bytes = 1000;
        match *self {
            Fake::HalfResolution => decoded.iter_mut().for_each(halve),
            Fake::Drops(n) => {
                decoded.remove(n);
                keyframes.remove(n);
            }
            Fake::OneKeyframe => keyframes.iter_mut().skip(1).for_each(|k| *k = false),
            Fake::TooBig => bytes = spec.cap() + 1,
            _ => {}
        }
        Ok(Trip {
            decoded,
            keyframes,
            bytes,
            encode_secs: 0.1,
        })
    }
}

/// `p` at half its resolution, brought back up by repeating each sample (a 2×2 box average
/// down, nearest up): what an encoder that scaled the picture down would give.
fn halve(p: &mut Nv12) {
    let (w, h) = (p.size.width as usize, p.size.height as usize);
    let box_y = |x: usize, y: usize| {
        let at = |xx: usize, yy: usize| u32::from(p.y[yy.min(h - 1) * w + xx.min(w - 1)]);
        ((at(x, y) + at(x + 1, y) + at(x, y + 1) + at(x + 1, y + 1)) / 4) as u8
    };
    let mut y = vec![0u8; w * h];
    for row in 0..h {
        for col in 0..w {
            y[row * w + col] = box_y(col & !1, row & !1);
        }
    }
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    let mut uv = p.uv.clone();
    for row in 0..ch {
        for col in 0..cw {
            let (sr, sc) = (row & !1, col & !1);
            uv[2 * (row * cw + col)] = p.uv[2 * (sr * cw + sc)];
            uv[2 * (row * cw + col) + 1] = p.uv[2 * (sr * cw + sc) + 1];
        }
    }
    p.y = y;
    p.uv = uv;
}

fn row(backend: &str, class: VendorClass, codec: VideoCodec, hw: bool) -> EncoderCaps {
    EncoderCaps {
        backend: backend.into(),
        class,
        codec,
        hw,
        intra_only: false,
        intra_fps: None,
        session_limit: None,
        adapter: Some(fin_media::jobs::AdapterId {
            vendor_id: 0x1002,
            device_id: 0x7550,
            driver_major: Some(32),
        }),
        env_id: Some("0123456789abcdef".into()),
        export_quality: None,
    }
}

fn mf_hw() -> EncoderCaps {
    row("mf-hw", VendorClass::Gpu, VideoCodec::H264, true)
}

#[test]
fn qualify_passes_a_good_encoder() {
    let c = check(&mf_hw(), &Fake::PassThrough, &SMALL).unwrap();
    assert!(c.pass, "{c:?}");
    assert_eq!(c.failure, None);
    // The environment the check ran under: the row's (#285).
    assert_eq!(c.env_id.as_deref(), Some("0123456789abcdef"));
    assert_eq!(c.frames, SMALL.frames);
    let worst = c.worst.unwrap();
    assert_eq!(
        worst.psnr, PSNR_CAP,
        "identical frames: PSNR capped, never infinite"
    );
    assert_eq!(worst.ssim, 1.0);
    assert_eq!(
        (c.backend.as_str(), c.class, c.codec),
        ("mf-hw", VendorClass::Gpu, VideoCodec::H264)
    );
    assert_eq!(c.adapter.unwrap().device_id, 0x7550);
    assert_eq!(c.fps, 120);
    // It serialises with finite numbers (JSON has no infinity).
    let v = serde_json::to_value(&c).unwrap();
    assert_eq!(v["worst"]["psnr"], serde_json::json!(100.0));
    assert!(v.get("failure").is_none());
}

#[test]
fn qualify_fails_a_blurry_encoder() {
    let c = check(&mf_hw(), &Fake::HalfResolution, &SMALL).unwrap();
    assert!(!c.pass, "{c:?}");
    let worst = c.worst.expect("the frames were measured");
    assert!(worst.psnr < PSNR_FLOOR, "{worst:?}");
    assert_eq!(c.failure, Some(QualifyFailure::Psnr), "{c:?}");
    assert_eq!(c.frames, SMALL.frames);
    let v = serde_json::to_value(&c).unwrap();
    assert_eq!(v["failure"], "psnr");
    assert!(v["worst"]["psnr"].as_f64().unwrap() < PSNR_FLOOR);
}

#[test]
fn qualify_fails_a_dropped_frame() {
    let c = check(&mf_hw(), &Fake::Drops(4), &SMALL).unwrap();
    assert!(!c.pass, "{c:?}");
    assert_eq!(c.failure, Some(QualifyFailure::FrameCount));
    assert_eq!(c.frames, SMALL.frames - 1);
    // Frame 5 came back where frame 4 belongs: its id is wrong too, and the measures of the
    // frames that matched are kept.
    assert!(c.worst.is_some());
}

#[test]
fn qualify_fails_missing_keyframes_an_oversized_stream_and_a_hang() {
    let c = check(&mf_hw(), &Fake::OneKeyframe, &SMALL).unwrap();
    assert_eq!(
        (c.pass, c.failure, c.frame),
        (false, Some(QualifyFailure::Keyframes), Some(6))
    );
    let c = check(&mf_hw(), &Fake::TooBig, &SMALL).unwrap();
    assert_eq!((c.pass, c.failure), (false, Some(QualifyFailure::Size)));
    let c = check(&mf_hw(), &Fake::Hangs, &SMALL).unwrap();
    assert_eq!((c.pass, c.failure), (false, Some(QualifyFailure::Encode)));
    assert_eq!(c.code.as_deref(), Some("ENCODER_HUNG"));
    assert_eq!((c.worst, c.frames), (None, 0));
}

/// Only quality failures are verdicts kept until the key changes; an encode, open, hang or
/// decode error judged nothing and is checked again (review of Task 31).
#[test]
fn only_quality_failures_are_verdicts() {
    for f in [
        QualifyFailure::Psnr,
        QualifyFailure::Ssim,
        QualifyFailure::FrameCount,
        QualifyFailure::FrameId,
        QualifyFailure::Keyframes,
        QualifyFailure::Size,
    ] {
        assert!(f.verdict(), "{f:?}");
    }
    assert!(!QualifyFailure::Encode.verdict());
    assert!(!QualifyFailure::Decode.verdict());
    let hung = check(&mf_hw(), &Fake::Hangs, &SMALL).unwrap();
    assert!(!hung.failure.unwrap().verdict());
    let dropped = check(&mf_hw(), &Fake::Drops(4), &SMALL).unwrap();
    assert!(dropped.failure.unwrap().verdict());
}

#[test]
fn the_check_is_t5s_method() {
    assert_eq!(Spec::T5.size, Size::new(1920, 1080));
    assert_eq!(
        (Spec::T5.frames, Spec::T5.fps, Spec::T5.bps),
        (60, 30, 8_000_000)
    );
    assert_eq!(Spec::T5.key_every, 30, "a closed 1 s GOP");
    assert_eq!((PSNR_FLOOR, SSIM_FLOOR), (38.0, 0.97));
    assert_eq!(Spec::T5.cap(), 4_000_000);
    // Every frame carries its id.
    for i in [0, 29, 59] {
        let f = Spec::T5.frame(i);
        assert_eq!(frame_id::read_id_y(&f.planes[0].data, 1920, 1080), Some(i));
    }
}

#[test]
fn only_hardware_encoders_are_checked() {
    let rows = [
        mf_hw(),
        row("mf-ms", VendorClass::Os, VideoCodec::H264, false),
        row("videotoolbox", VendorClass::Os, VideoCodec::H264, true),
        row("svt-av1", VendorClass::Software, VideoCodec::Av1, false),
        // VideoToolbox's software session (a VM): the row's `hw`, as the chooser reads it.
        row("videotoolbox", VendorClass::Os, VideoCodec::Hevc, false),
    ];
    let all = EncoderQualityParams::default();
    let names: Vec<_> = targets(&rows, &all)
        .iter()
        .map(|r| r.backend.as_str())
        .collect();
    assert_eq!(names, ["mf-hw", "videotoolbox"]);
    let one = EncoderQualityParams {
        encoders: vec![BackendRef {
            backend: "videotoolbox".into(),
            codec: VideoCodec::H264,
        }],
    };
    let names: Vec<_> = targets(&rows, &one)
        .iter()
        .map(|r| r.backend.as_str())
        .collect();
    assert_eq!(names, ["videotoolbox"]);
}

/// The machine's round trip through `open_encoder` (`Qualify`) and this machine's decoder, on
/// the encoder every build has (SVT-AV1, read back by dav1d): the plumbing a hardware encoder's
/// check runs through on macOS and Windows.
#[test]
fn qualify_runs_through_open_encoder() {
    let caps = ProbeResult::software_only();
    let encoder = (caps.encoders().iter())
        .find(|e| e.entry().name == "svt-av1")
        .cloned()
        .expect("every build has SVT-AV1");
    let coder = Machine {
        encoder,
        codec: VideoCodec::Av1,
        decoders: &caps,
        cancel: Default::default(),
    };
    let svt = row("svt-av1", VendorClass::Software, VideoCodec::Av1, false);
    let c = check(&svt, &coder, &SMALL).unwrap();
    // Every frame came back with its id, keyframes where asked, within the cap, measured. (The
    // floor is a hardware encoder's at 1080p: SVT-AV1's VBR on 12 small frames undershoots its
    // target, so only the plumbing is asserted here.)
    assert_eq!(c.frames, SMALL.frames, "{c:?}");
    assert!(
        matches!(
            c.failure,
            None | Some(QualifyFailure::Psnr | QualifyFailure::Ssim)
        ),
        "{c:?}"
    );
    let worst = c.worst.unwrap();
    assert!(worst.psnr > 25.0 && worst.ssim > 0.9, "{worst:?}");
    assert!(c.bytes > 0 && c.bytes <= SMALL.cap(), "{c:?}");
    assert!(c.fps > 0);
}

/// A platform decoder's NV12 picture (VideoToolbox, Media Foundation): the UV plane's `width`
/// counts sample pairs, two bytes each, and rows are padded. Read back tight, as I420 is.
#[test]
fn nv12_read_back_takes_two_bytes_a_chroma_sample() {
    use fin_codecs::Plane;
    let size = Size::new(6, 4);
    let pad = |w: usize, h: usize, stride: usize, f: &dyn Fn(usize, usize) -> u8| -> Vec<u8> {
        (0..h)
            .flat_map(|r| (0..stride).map(move |c| if c < w { f(r, c) } else { 0xee }))
            .collect()
    };
    let y = pad(6, 4, 8, &|r, c| (r * 6 + c) as u8);
    let uv = pad(6, 2, 8, &|r, c| (100 + r * 6 + c) as u8);
    let nv12 = [
        Plane {
            data: y.clone(),
            stride: 8,
            width: 6,
            height: 4,
        },
        Plane {
            data: uv,
            stride: 8,
            width: 3,
            height: 2,
        },
        Plane {
            data: vec![],
            stride: 0,
            width: 0,
            height: 0,
        },
    ];
    let got = tight_nv12(PixelFormat::Nv12, size, &nv12).unwrap();
    assert_eq!(got.y, (0..24).collect::<Vec<u8>>());
    assert_eq!(got.uv, (100..112).collect::<Vec<u8>>());
    // The same picture as I420 reads back the same.
    let u = pad(3, 2, 4, &|r, c| (100 + r * 6 + 2 * c) as u8);
    let v = pad(3, 2, 4, &|r, c| (101 + r * 6 + 2 * c) as u8);
    let i420 = [
        Plane {
            data: y,
            stride: 8,
            width: 6,
            height: 4,
        },
        Plane {
            data: u,
            stride: 4,
            width: 3,
            height: 2,
        },
        Plane {
            data: v,
            stride: 4,
            width: 3,
            height: 2,
        },
    ];
    assert_eq!(tight_nv12(PixelFormat::I420, size, &i420).unwrap(), got);
}

/// A decoder's plane smaller than the picture is `DECODE_FAILED` (not a verdict), never a panic.
#[test]
fn a_short_plane_is_a_decode_failure() {
    use fin_codecs::Plane;
    let plane = |w: u32, h: u32| Plane {
        data: vec![0; (w * h) as usize],
        stride: w as usize,
        width: w,
        height: h,
    };
    let planes = [plane(6, 4), plane(2, 2), plane(0, 0)];
    let e = tight_nv12(PixelFormat::Nv12, Size::new(6, 4), &planes).unwrap_err();
    assert_eq!(e.code, "DECODE_FAILED", "{e:?}");
}

/// 6E Batch J review (Windows dual GPU): the check opens the capability probe's GPU before it
/// probes, so the encoders it checks are those of the adapter the job's backends are bound to
/// (Windows remakes `warm.probe` there, `Warm::bind_adapter`). Lavapipe here (`FIN_GPU`).
#[test]
fn the_check_probes_on_the_capability_probes_gpu() {
    let mut family = crate::media::MediaFamily::new(true);
    let warm = &mut family.state;
    assert!(warm.gpu.is_none() && warm.report.is_none());
    let check = |warm: &mut Warm| match checks(warm, &EncoderQualityParams::default()) {
        Ok(r) => r,
        Err(e) => panic!("the check failed: {e:?}"),
    };
    let mut got = check(warm);
    // #1018: under load the probe can run out of time; its provisional report is not kept, and
    // the next check probes again (as the server's re-probe does) until one is kept.
    for _ in 1..5 {
        if warm.report.is_some() {
            break;
        }
        eprintln!(
            "notice: a provisional probe (a timeout or an open failure under load); checking again"
        );
        got = check(warm);
    }
    // #1018 (c16833): a kept (final) report never left VideoToolbox out for an open failure,
    // whatever its code (-12915 reads `CODEC_UNAVAILABLE` and is transient; a Mac has the
    // encoder): that one is provisional, not kept.
    for x in warm.report.iter().flat_map(|r| &r.excluded) {
        let open_failed = x.reason == fin_media::jobs::ExclusionReason::OpenFailed;
        assert!(
            !(cfg!(target_os = "macos") && x.backend == "videotoolbox" && open_failed),
            "an open failure under load gave a final report: {x:?}"
        );
    }
    assert_eq!(got.check_version, QUALITY_CHECK_VERSION);
    let Some(gpu) = warm.gpu.as_ref() else {
        assert!(
            std::env::var("FIN_REQUIRE_GPU").as_deref() != Ok("1"),
            "FIN_REQUIRE_GPU=1 but no GPU opened"
        );
        eprintln!("notice: no GPU here; the binding half skipped");
        return;
    };
    assert_eq!(
        warm.backends.adapter(),
        Some(crate::media::adapter_binding(&gpu.gpu)),
        "the check's backends are bound to the probe's GPU"
    );
    assert!(warm.report.is_some(), "probed once the GPU was bound");
}

/// 6E Batch J review (VideoToolbox session mode): a hardware-preferring backend whose session
/// runs in software gave no verdict on the hardware encoder (`encode`, `ENCODER_NOT_HARDWARE`),
/// so `finisherd` keeps nothing for it.
#[test]
fn a_software_session_is_no_hardware_verdict() {
    use fin_codecs::testing::fake::FakeEncoderBackend;
    let vt = FakeEncoderBackend::new("videotoolbox", true, &[VideoCodec::H264])
        .reporting_hw(Some(false))
        .arc();
    let decoders = ProbeResult::software_only();
    let coder = Machine {
        encoder: vt.clone(),
        codec: VideoCodec::H264,
        decoders: &decoders,
        cancel: Default::default(),
    };
    let r = row("videotoolbox", VendorClass::Os, VideoCodec::H264, true);
    let c = check(&r, &coder, &SMALL).unwrap();
    assert!(!c.pass);
    assert_eq!(c.failure, Some(QualifyFailure::Encode));
    assert_eq!(c.code.as_deref(), Some("ENCODER_NOT_HARDWARE"));
    assert!(!c.failure.unwrap().verdict());
    assert_eq!(vt.opened.load(std::sync::atomic::Ordering::SeqCst), 1);
}

/// 6E Batch J re-review: a session that does not say whether it is hardware (no
/// `UsingHardwareAcceleratedVideoEncoder` answer) qualifies nothing either: a hardware verdict
/// needs the session's own `Some(true)`, not its backend's preference.
#[test]
fn a_session_of_unknown_mode_is_no_hardware_verdict() {
    use fin_codecs::testing::fake::FakeEncoderBackend;
    let decoders = ProbeResult::software_only();
    let r = row("videotoolbox", VendorClass::Os, VideoCodec::H264, true);
    let silent = FakeEncoderBackend::new("videotoolbox", true, &[VideoCodec::H264])
        .reporting_hw(None)
        .arc();
    let coder = Machine {
        encoder: silent,
        codec: VideoCodec::H264,
        decoders: &decoders,
        cancel: Default::default(),
    };
    let c = check(&r, &coder, &SMALL).unwrap();
    assert_eq!(c.failure, Some(QualifyFailure::Encode));
    assert_eq!(c.code.as_deref(), Some("ENCODER_NOT_HARDWARE"));
    assert!(!c.failure.unwrap().verdict());
}

/// The machine's round trip on SVT-AV1, read back by a lone fake `d3d11va` (the decoder that
/// opens in a session and reads the job's cancel) of `behaviour`, under `cancel`.
fn read_back_by(
    behaviour: fin_codecs::testing::fake::DecodeBehaviour,
    cancel: bool,
) -> Result<EncoderCheck, JobError> {
    use fin_codecs::testing::fake::FakeDecoderBackend;
    let caps = ProbeResult::software_only();
    let encoder = (caps.encoders().iter())
        .find(|e| e.entry().name == "svt-av1")
        .cloned()
        .expect("every build has SVT-AV1");
    let hw = FakeDecoderBackend::new("d3d11va", true, &[VideoCodec::Av1])
        .behaving(behaviour)
        .arc();
    let decoders = ProbeResult::new(vec![hw as Arc<dyn fin_codecs::DecoderBackend>], Vec::new());
    let coder = Machine {
        encoder,
        codec: VideoCodec::Av1,
        decoders: &decoders,
        cancel: Arc::new(AtomicBool::new(cancel)),
    };
    let svt = row("svt-av1", VendorClass::Software, VideoCodec::Av1, false);
    check(&svt, &coder, &SMALL)
}

/// #555: a cancel that ends the read-back's wait on a stuck session is the job's
/// `JOB_CANCELLED`, never a `decode` check row the host would keep for the encoder.
#[test]
fn a_cancelled_read_back_is_the_jobs_error_not_a_check() {
    use fin_codecs::testing::fake::DecodeBehaviour;
    let e = read_back_by(DecodeBehaviour::Hang, true).unwrap_err();
    assert_eq!(e.code, "JOB_CANCELLED", "{e:?}");
    // A read-back that fails on its own is still the check's `decode` failure.
    let c = read_back_by(DecodeBehaviour::Corrupt, false).unwrap();
    assert_eq!(c.failure, Some(QualifyFailure::Decode), "{c:?}");
}

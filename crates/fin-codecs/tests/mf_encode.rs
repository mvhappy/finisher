//! Media Foundation encode (plan 6B-1 Task 7, spec §13.2 T5, §13.5): H.264 round trips through
//! Media Foundation decode (Task 6) at the T5 bar on Microsoft's MFT, the adapter's hardware
//! MFT and Microsoft's AVC DX12 encoder (`mf-dx12`, 6E Task 33); a hardware MFT is never opened
//! for a matte and is chosen for a proxy, the GPU vendor's before the DX12 one (an export's is
//! the worker's quality gate, #544); GOPs closed and bounded (read back from `stss`, each
//! decoding alone); intra-only on request; the record known before the first frame; an export
//! signals the level it derives on each MFT, and a stream that breaks that level's reference
//! decoder is detected (`ENCODE_FAILED {reason: level}`, 6E Task 33); no Media Foundation (an N
//! edition) leaves no H.264 encoder; a hardware MFT that stalls falls back.
//! Measurements are printed (`--nocapture`). A machine without an encoder skips with a notice;
//! `FIN_REQUIRE_PLATFORM_CODECS=1` makes that a failure.

#![cfg(windows)]

use std::io::Cursor;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use fin_codecs::fit;
use fin_codecs::fixture::{encode_all, timing};
use fin_codecs::mf::{self, MfEncoderBackend};
use fin_codecs::{
    DecoderConfig, EncodedPacket, EncoderBackend, EncoderConfig, EncoderSession, FallbackReason,
    FrameReader, Gop, ProbeResult, RateControl, RawFrame, open_decoder, open_encoder,
};
use fin_container::{CodecConfig, Demuxer, Limits, Mp4Options, Mp4Writer, VideoTrackConfig};
use fin_core::Rational;
use fin_media::backend::{EncodePurpose, VendorClass};
use fin_media::export::fit::H264Level;
use fin_media::testing::{pattern, read_id_y};
use fin_media::{ColourTags, PixelFormat, Rotation, Size, VideoCodec};

/// The stall hook and the Media Foundation hook are process-wide.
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

fn cfg(size: Size, gop: Gop, rc: RateControl, purpose: EncodePurpose) -> EncoderConfig {
    EncoderConfig {
        codec: VideoCodec::H264,
        profile: None,
        size,
        rate: Rational::from_int(30),
        gop,
        rc,
        purpose,
        adapter: None,
        preset: None,
        threads: 1,
        colour: ColourTags::BT709,
    }
}

fn gop(every: u32) -> Gop {
    Gop {
        key_every_frames: every,
        closed: true,
        intra_only: false,
        b_frames: false,
    }
}

fn platform() -> ProbeResult {
    mf::platform(None)
}

/// Which encoder a purpose's tests exercise: `Proxy` the hardware MFT first, the others
/// Microsoft's.
fn backend_for(purpose: EncodePurpose) -> &'static str {
    match purpose {
        EncodePurpose::Proxy => "mf-hw",
        _ => "mf-ms",
    }
}

/// The backends a purpose's session opens from: a proxy's the whole platform, the others only
/// Microsoft's MFT. Since 6E OD4 the registry may give an export the hardware MFT (whether it
/// may is the worker's quality gate, #544), so these tests open Microsoft's directly and run on
/// a host whose hardware MFT opens.
fn backends_for(purpose: EncodePurpose) -> ProbeResult {
    let p = platform();
    match purpose {
        EncodePurpose::Proxy => p,
        _ => p.keeping_encoders(|e| e.entry().name == "mf-ms"),
    }
}

/// An open session for `c`, or `None` (skipped) when this machine lacks the encoder the purpose
/// should get.
fn open(c: &EncoderConfig) -> Option<EncoderSession> {
    let s = match open_encoder(c, &backends_for(c.purpose)) {
        Ok(s) => s,
        Err(e) if e.code == "CODEC_UNAVAILABLE" => {
            skip(&format!("no Media Foundation H.264 encoder here ({e})"));
            return None;
        }
        Err(e) => panic!("{e:?}"),
    };
    let want = backend_for(c.purpose);
    // A listed hardware MFT that did not open (the next candidate opened instead): accepted
    // with a notice, as the probe leaves it out (#493); `FIN_REQUIRE_HW_ENCODER=1` fails.
    let unopened =
        (s.fell_back().iter()).any(|n| n.from == want && n.reason == FallbackReason::OpenFailed);
    if unopened {
        hw_encoder_did_not_open(&format!("{want} did not open for {:?}", c.purpose));
        return None;
    }
    if s.entry().name != want {
        skip(&format!(
            "no {} here for {:?}",
            backend_for(c.purpose),
            c.purpose
        ));
        return None;
    }
    Some(s)
}

fn nv12_frames(size: Size, n: u32) -> Vec<RawFrame> {
    (0..n)
        .map(|i| {
            let p = pattern(i, size.width, size.height, 7);
            let uv = p.u.iter().zip(&p.v).flat_map(|(&u, &v)| [u, v]).collect();
            RawFrame::nv12(size, p.y, uv)
        })
        .collect()
}

fn encode(s: &mut EncoderSession, frames: &[RawFrame]) -> (Vec<EncodedPacket>, Duration) {
    let t = Instant::now();
    let packets = encode_all(s, frames.len() as u32, |i| frames[i as usize].clone()).unwrap();
    (packets, t.elapsed())
}

fn mux(config: CodecConfig, size: Size, packets: &[EncodedPacket]) -> Vec<u8> {
    let (timescale, tick) = timing(Rational::from_int(30));
    let mut w = Mp4Writer::new(Cursor::new(Vec::new()), Mp4Options::default()).unwrap();
    let track = w
        .add_video(VideoTrackConfig {
            config,
            coded: size,
            timescale,
            rotation: Rotation::R0,
            pixel_aspect: Rational::from_int(1),
            colour: ColourTags::BT709,
            hdr: None,
        })
        .unwrap();
    for (k, p) in packets.iter().enumerate() {
        assert_eq!(
            p.pts, k as i64,
            "packets in presentation order, one a frame"
        );
        let at = k as i64 * tick as i64;
        w.write(track, &p.data, at, at, tick, p.keyframe).unwrap();
    }
    w.finish().unwrap().into_inner()
}

fn psnr(a: &[u8], b: &[u8]) -> f64 {
    let mse = (a.iter().zip(b))
        .map(|(&x, &y)| (f64::from(x) - f64::from(y)).powi(2))
        .sum::<f64>()
        / a.len() as f64;
    if mse == 0.0 {
        f64::INFINITY
    } else {
        10.0 * (255.0 * 255.0 / mse).log10()
    }
}

/// Mean SSIM of two luma planes in 8×8 windows stepped by 4 (as `apple_encode.rs`).
fn ssim(x: &[u8], y: &[u8], width: usize) -> f64 {
    let h = x.len() / width;
    let (c1, c2) = ((0.01f64 * 255.0).powi(2), (0.03f64 * 255.0).powi(2));
    let (mut total, mut windows) = (0f64, 0u32);
    for top in (0..=h - 8).step_by(4) {
        for left in (0..=width - 8).step_by(4) {
            let (mut sx, mut sy, mut sxx, mut syy, mut sxy) = (0f64, 0f64, 0f64, 0f64, 0f64);
            for r in top..top + 8 {
                for c in left..left + 8 {
                    let (p, q) = (f64::from(x[r * width + c]), f64::from(y[r * width + c]));
                    sx += p;
                    sy += q;
                    sxx += p * p;
                    syy += q * q;
                    sxy += p * q;
                }
            }
            let (mx, my) = (sx / 64.0, sy / 64.0);
            let (vx, vy, cov) = (
                sxx / 64.0 - mx * mx,
                syy / 64.0 - my * my,
                sxy / 64.0 - mx * my,
            );
            total += ((2.0 * mx * my + c1) * (2.0 * cov + c2))
                / ((mx * mx + my * my + c1) * (vx + vy + c2));
            windows += 1;
        }
    }
    total / f64::from(windows)
}

fn reader(file: Vec<u8>) -> FrameReader<Cursor<Vec<u8>>> {
    FrameReader::open(Cursor::new(file), &Limits::default(), &platform()).unwrap()
}

fn sync_samples(file: &[u8]) -> Vec<bool> {
    let d = Demuxer::open(Cursor::new(file.to_vec()), &Limits::default()).unwrap();
    let t = d.video().unwrap();
    (0..t.sample_count())
        .map(|n| t.sample(n).unwrap().keyframe)
        .collect()
}

/// The H.264 NAL unit types of a sample (4-byte lengths).
fn nal_types(data: &[u8]) -> Vec<u8> {
    let (mut out, mut at) = (Vec::new(), 0);
    while at + 4 <= data.len() {
        let len = u32::from_be_bytes(data[at..at + 4].try_into().unwrap()) as usize;
        out.push(data[at + 4] & 0x1f);
        at += 4 + len;
    }
    out
}

/// Encodes the pattern under `c`, decodes it with Media Foundation, checks every frame's id and
/// T5 (PSNR ≥ 38 dB over Y, U and V; SSIM ≥ 0.97 over Y); prints and returns (PSNR, SSIM, fps).
fn round_trip(size: Size, bps: u32, purpose: EncodePurpose) -> Option<(f64, f64, f64)> {
    let c = cfg(size, gop(15), RateControl::Vbr { bps }, purpose);
    let mut s = open(&c)?;
    let frames = 60;
    let input = nv12_frames(size, frames);
    let (packets, took) = encode(&mut s, &input);
    assert_eq!(packets.len(), frames as usize, "one packet a frame");
    let config = s.config().unwrap();
    let CodecConfig::Avc { avcc } = &config else {
        panic!("avcC, got {config:?}")
    };
    assert_eq!(avcc[1], 100, "H.264 High (profile_idc 100)");
    let mut r = reader(mux(config, size, &packets));
    assert_eq!(r.backend().0, "mf-ms");
    let (mut worst_psnr, mut worst_ssim) = (f64::INFINITY, f64::INFINITY);
    let (w, h) = (size.width as usize, size.height as usize);
    for (i, src) in input.iter().enumerate() {
        let f = r.frame(i).unwrap();
        assert_eq!((f.format, f.size), (PixelFormat::Nv12, size));
        assert_eq!(
            read_id_y(&f.planes[0].data, size.width, size.height),
            Some(i as u32),
            "frame {i}"
        );
        let mut a = f.planes[0].data.clone();
        a.extend_from_slice(&f.planes[1].data);
        let mut b = src.planes[0].data.clone();
        b.extend_from_slice(&src.planes[1].data);
        worst_psnr = worst_psnr.min(psnr(&a, &b));
        if i % 10 == 0 {
            worst_ssim = worst_ssim.min(ssim(&f.planes[0].data, &src.planes[0].data[..w * h], w));
        }
    }
    let fps = f64::from(frames) / took.as_secs_f64();
    eprintln!(
        "{} H.264 {}×{} at {} Mb/s: worst PSNR {worst_psnr:.2} dB, worst SSIM {worst_ssim:.4}, encode {fps:.0} fps ({:.1}× real time)",
        s.entry().name,
        size.width,
        size.height,
        bps / 1_000_000,
        fps / 30.0
    );
    assert!(worst_psnr >= 38.0, "PSNR {worst_psnr:.2} dB < 38");
    assert!(worst_ssim >= 0.97, "SSIM {worst_ssim:.4} < 0.97");
    Some((worst_psnr, worst_ssim, fps))
}

#[test]
fn ms_mft_round_trip_t5() {
    let _h = hooks();
    if round_trip(Size::new(1920, 1080), 8_000_000, EncodePurpose::Export).is_some() {
        round_trip(Size::new(960, 540), 2_000_000, EncodePurpose::Export);
    }
}

#[test]
fn hardware_mft_round_trip_t5() {
    let _h = hooks();
    if round_trip(Size::new(1920, 1080), 8_000_000, EncodePurpose::Proxy).is_some() {
        round_trip(Size::new(960, 540), 2_000_000, EncodePurpose::Proxy);
    }
}

/// The adapter's hardware MFT is listed first and is the proxy's; a matte skips it for Microsoft's
/// MFT (Task 3's filter over the real backends). An export and a QA render may open it since the
/// owner's amendment of 2026-11-17 (arch D13: a hardware encoder that passed the machine's quality
/// check, which `fin-workers`' encoder quality step decides; this registry only applies the policy).
#[test]
fn hardware_mft_never_matte() {
    let _h = hooks();
    let p = platform();
    let names: Vec<_> = p.encoders().iter().map(|e| e.entry().name).collect();
    assert_eq!(names, ["mf-hw", "mf-dx12", "mf-ms", "svt-av1"]);
    assert_eq!(
        MfEncoderBackend::hardware(None).entry().class,
        VendorClass::Gpu
    );
    assert_eq!(MfEncoderBackend::dx12(None).entry().class, VendorClass::Gpu);
    assert_eq!(MfEncoderBackend::microsoft().entry().class, VendorClass::Os);
    let size = Size::new(640, 360);
    let s = open_encoder(
        &cfg(size, gop(15), RateControl::Crf(30), EncodePurpose::Matte),
        &p,
    )
    .unwrap();
    assert_eq!((s.entry().name, s.hw()), ("mf-ms", false), "Matte");
    for purpose in [EncodePurpose::Export, EncodePurpose::QaRender] {
        let s = open_encoder(&cfg(size, gop(15), RateControl::Crf(30), purpose), &p).unwrap();
        assert!(
            ["mf-hw", "mf-dx12", "mf-ms"].contains(&s.entry().name),
            "{purpose:?}: {}",
            s.entry().name
        );
    }
    let Some(s) = open(&cfg(
        size,
        gop(15),
        RateControl::Crf(30),
        EncodePurpose::Proxy,
    )) else {
        return;
    };
    assert_eq!((s.entry().name, s.hw()), ("mf-hw", true));
}

/// Keyframes come at most every `key_every_frames`, the first sample is one, every keyframe is
/// an IDR, and a decoder started at any keyframe reads its GOP back (closed GOPs), on both MFTs.
#[test]
fn gop_is_closed_and_bounded() {
    let _h = hooks();
    let size = Size::new(640, 360);
    let every = 15;
    for purpose in [EncodePurpose::Export, EncodePurpose::Proxy] {
        let Some(mut s) = open(&cfg(size, gop(every), RateControl::Crf(30), purpose)) else {
            continue;
        };
        let name = s.entry().name;
        let (packets, _) = encode(&mut s, &nv12_frames(size, 100));
        let file = mux(s.config().unwrap(), size, &packets);
        let sync = sync_samples(&file);
        assert!(sync[0], "{name}: the first sample is a keyframe");
        let keys: Vec<usize> = (0..sync.len()).filter(|&i| sync[i]).collect();
        for w in keys.windows(2) {
            assert!(w[1] - w[0] <= every as usize, "{name}: keyframes {keys:?}");
        }
        assert!(
            100 - keys.last().unwrap() <= every as usize,
            "{name}: {keys:?}"
        );
        for (i, p) in packets.iter().enumerate() {
            assert_eq!(
                nal_types(&p.data).contains(&5),
                sync[i],
                "{name}: frame {i}: IDR exactly at sync samples"
            );
        }
        let d = Demuxer::open(Cursor::new(file.clone()), &Limits::default()).unwrap();
        let t = d.video().cloned().unwrap();
        let (mut d, mut buf) = (d, Vec::new());
        for (k, &start) in keys.iter().enumerate() {
            let end = keys.get(k + 1).copied().unwrap_or(100);
            let mut dec = open_decoder(&DecoderConfig::new(&t), &platform()).unwrap();
            let mut ids = Vec::new();
            for n in start..end {
                d.read_sample(t.track, n as u32, &mut buf).unwrap();
                dec.send(&buf, t.sample(n).unwrap().cts).unwrap();
                while let Some(f) = dec.receive().unwrap() {
                    ids.push(read_id_y(&f.planes[0].data, 640, 360));
                }
            }
            dec.finish().unwrap();
            while let Some(f) = dec.receive().unwrap() {
                ids.push(read_id_y(&f.planes[0].data, 640, 360));
            }
            let want: Vec<_> = (start..end).map(|i| Some(i as u32)).collect();
            assert_eq!(ids, want, "{name}: the GOP at {start} decodes alone");
        }
        eprintln!("{name}: keyframes at {keys:?}");
    }
}

#[test]
fn intra_only_when_asked() {
    let _h = hooks();
    for purpose in [EncodePurpose::Export, EncodePurpose::Proxy] {
        for (size, bps) in [
            (Size::new(960, 540), 6_000_000),
            (Size::new(1920, 1080), 20_000_000),
        ] {
            let g = Gop {
                intra_only: true,
                ..gop(15)
            };
            let Some(mut s) = open(&cfg(size, g, RateControl::Vbr { bps }, purpose)) else {
                break;
            };
            let (packets, took) = encode(&mut s, &nv12_frames(size, 60));
            let file = mux(s.config().unwrap(), size, &packets);
            assert!(
                sync_samples(&file).iter().all(|&k| k),
                "every sample a sync sample"
            );
            for (i, p) in packets.iter().enumerate() {
                let slices: Vec<u8> = nal_types(&p.data)
                    .into_iter()
                    .filter(|t| matches!(t, 1 | 5))
                    .collect();
                assert!(
                    !slices.is_empty() && slices.iter().all(|&t| t == 5),
                    "frame {i}: {slices:?}"
                );
            }
            let mut r = reader(file);
            for i in [0, 29, 59] {
                assert_eq!(
                    read_id_y(&r.frame(i).unwrap().planes[0].data, size.width, size.height),
                    Some(i as u32)
                );
            }
            let fps = 60.0 / took.as_secs_f64();
            eprintln!(
                "{} intra-only {}×{}: {fps:.0} fps ({:.1}× real time)",
                s.entry().name,
                size.width,
                size.height,
                fps / 30.0
            );
        }
    }
}

/// The record is there before any frame, and the stream's own sets match it.
#[test]
fn config_is_known_before_the_first_frame() {
    let _h = hooks();
    let size = Size::new(640, 360);
    for purpose in [EncodePurpose::Export, EncodePurpose::Proxy] {
        let Some(mut s) = open(&cfg(size, gop(15), RateControl::Crf(30), purpose)) else {
            continue;
        };
        let t = Instant::now();
        let before = s.config().unwrap();
        let (packets, _) = encode(&mut s, &nv12_frames(size, 5));
        assert_eq!(s.config().unwrap(), before);
        assert!(
            packets[0].keyframe && nal_types(&packets[0].data).contains(&5),
            "an IDR first"
        );
        assert!(
            packets
                .iter()
                .all(|p| !nal_types(&p.data).iter().any(|t| matches!(t, 7..=9))),
            "no in-band sets or AUDs"
        );
        eprintln!(
            "{}: config and 5 frames in {:?}",
            s.entry().name,
            t.elapsed()
        );
    }
}

/// An N edition without the Media Feature Pack (simulated: `mfplat.dll` reported missing): no
/// Media Foundation encoder is a candidate, H.264 is `CODEC_UNAVAILABLE`, AV1 still encodes
/// with SVT-AV1.
#[test]
fn n_edition_guidance() {
    let _h = hooks();
    mf::testing::hide_media_foundation(true);
    let p = platform();
    let h264 = open_encoder(
        &cfg(
            Size::new(320, 180),
            gop(15),
            RateControl::Crf(30),
            EncodePurpose::Export,
        ),
        &p,
    )
    .err();
    let mut av1 = cfg(
        Size::new(320, 180),
        gop(15),
        RateControl::Crf(40),
        EncodePurpose::Export,
    );
    av1.codec = VideoCodec::Av1;
    let av1 = open_encoder(&av1, &p).map(|s| s.entry().name);
    let has = mf::media_foundation();
    mf::testing::hide_media_foundation(false);
    assert!(!has);
    let e = h264.expect("no H.264 encoder");
    assert_eq!(e.code, "CODEC_UNAVAILABLE");
    assert_eq!(e.details["guidance"], "mediaFeaturePack", "{e:?}");
    assert!(
        e.fix
            .as_deref()
            .unwrap_or("")
            .contains("Media Feature Pack"),
        "{e:?}"
    );
    assert_eq!(av1.unwrap(), "svt-av1");
}

/// A hardware MFT that stops producing output (the stall hook) is abandoned at the session's
/// deadline and Microsoft's MFT encodes the proxy from its first frame.
#[test]
fn hardware_mft_hang_falls_back() {
    let _h = hooks();
    let size = Size::new(320, 180);
    let c = cfg(size, gop(15), RateControl::Crf(30), EncodePurpose::Proxy);
    let Some(s) = open(&c) else { return };
    drop(s);
    mf::testing::stall_hardware_encoders(true);
    let mut s = open_encoder(&c, &platform())
        .unwrap()
        .with_hang_deadline(Duration::from_secs(2));
    assert_eq!(s.entry().name, "mf-hw");
    let (packets, took) = encode(&mut s, &nv12_frames(size, 30));
    mf::testing::stall_hardware_encoders(false);
    assert_eq!(s.entry().name, "mf-ms");
    let notes = s.fell_back();
    assert_eq!(notes.len(), 1);
    assert_eq!(
        (notes[0].from, notes[0].to, notes[0].reason),
        ("mf-hw", "mf-ms", FallbackReason::Hung)
    );
    let mut r = reader(mux(s.config().unwrap(), size, &packets));
    for i in 0..30 {
        assert_eq!(
            read_id_y(&r.frame(i).unwrap().planes[0].data, 320, 180),
            Some(i as u32)
        );
    }
    eprintln!("hung hardware MFT replaced in {took:?}");
}

/// Every adapter's hardware MFT opens and encodes (AMD's on the RX 9070 XT does only without a
/// device of ours), with the record before the first frame; the stream starts with an IDR and
/// reads back frame for frame.
#[test]
fn config_before_the_first_frame_on_every_adapter() {
    let _h = hooks();
    let size = Size::new(640, 360);
    let mut seen = 0;
    for luid in mf::testing::adapters() {
        let p = mf::platform(mf::adapter(Some(luid)));
        let c = cfg(size, gop(15), RateControl::Crf(30), EncodePurpose::Proxy);
        let listed =
            MfEncoderBackend::hardware(mf::adapter(Some(luid))).encodes(VideoCodec::H264, None);
        let mut s = open_encoder(&c, &p).unwrap();
        if !listed {
            eprintln!("notice: adapter {luid:#x} has no hardware H.264 encoder MFT");
            continue;
        }
        // Its hardware MFT is there, so it must open (no fallback to the next candidate), unless
        // it cannot open at all here, which the probe would leave out (#493).
        let unopened = (s.fell_back().iter())
            .any(|n| n.from == "mf-hw" && n.reason == FallbackReason::OpenFailed);
        if unopened {
            hw_encoder_did_not_open(&format!(
                "adapter {luid:#x}'s hardware H.264 encoder MFT did not open"
            ));
            continue;
        }
        assert_eq!(s.entry().name, "mf-hw", "{luid:#x}: {:?}", s.fell_back());
        let before = s.config().unwrap();
        let (packets, _) = encode(&mut s, &nv12_frames(size, 20));
        assert_eq!(s.entry().name, "mf-hw", "{luid:#x}: no fallback");
        assert_eq!(s.config().unwrap(), before);
        assert_eq!(packets.len(), 20);
        assert!(packets[0].keyframe && nal_types(&packets[0].data).contains(&5));
        let mut r = reader(mux(before, size, &packets));
        for i in 0..20 {
            let f = r.frame(i).unwrap();
            assert_eq!(
                read_id_y(&f.planes[0].data, 640, 360),
                Some(i as u32),
                "{luid:#x} frame {i}"
            );
        }
        seen += 1;
    }
    if seen == 0 {
        skip("no hardware H.264 encoder MFT on any adapter");
    }
}

/// A constant quantiser opens on both MFTs and orders size and quality (QP 18 bigger and better
/// than QP 42), frame ids exact.
#[test]
fn cqp_bounds_the_quantiser() {
    let _h = hooks();
    let size = Size::new(640, 360);
    for purpose in [EncodePurpose::Export, EncodePurpose::Proxy] {
        let mut sizes = Vec::new();
        for q in [18u8, 42] {
            let Some(mut s) = open(&cfg(size, gop(15), RateControl::Cqp(q), purpose)) else {
                break;
            };
            let input = nv12_frames(size, 30);
            let (packets, _) = encode(&mut s, &input);
            let mut r = reader(mux(s.config().unwrap(), size, &packets));
            let mut worst = f64::INFINITY;
            for (i, src) in input.iter().enumerate() {
                let f = r.frame(i).unwrap();
                assert_eq!(read_id_y(&f.planes[0].data, 640, 360), Some(i as u32));
                worst = worst.min(psnr(&f.planes[0].data, &src.planes[0].data));
            }
            let bytes: usize = packets.iter().map(|p| p.data.len()).sum();
            eprintln!(
                "{} QP {q}: {bytes} bytes, worst Y PSNR {worst:.1} dB",
                s.entry().name
            );
            sizes.push((bytes, worst));
        }
        if let [a, b] = sizes[..] {
            assert!(
                a.0 > b.0 && a.1 > b.1,
                "{purpose:?}: QP 18 {a:?} vs QP 42 {b:?}"
            );
        }
    }
}

/// `name`'s session for `c` from this machine's Media Foundation encoders alone, or `None`
/// (skipped) when it is not here; a hardware MFT that is listed but does not open is accepted
/// with a notice (#493) unless `FIN_REQUIRE_HW_ENCODER=1`.
fn open_only(name: &str, c: &EncoderConfig) -> Option<EncoderSession> {
    let p = platform().keeping_encoders(|e| e.entry().name == name);
    let listed = p
        .encoders()
        .iter()
        .any(|e| e.encodes(VideoCodec::H264, None));
    if !listed {
        skip(&format!("no {name} H.264 encoder here"));
        return None;
    }
    match open_encoder(c, &p) {
        Ok(s) => Some(s),
        Err(e)
            if name != "mf-ms"
                && matches!(e.code.as_str(), "ENCODE_FAILED" | "CODEC_UNAVAILABLE") =>
        {
            hw_encoder_did_not_open(&format!("{name} is listed but did not open ({e})"));
            None
        }
        Err(e) => panic!("{name}: {e:?}"),
    }
}

/// 6E Task 33 (6B-1 OD2): with the GPU vendor's MFT hidden (as on a GPU whose driver has none),
/// a proxy opens Microsoft's AVC DX12 encoder (`mf-dx12`, class `gpu`, hardware) before
/// Microsoft's software MFT, and its stream reads back frame for frame from an IDR.
#[test]
fn dx12_proxy_where_no_vendor_mft() {
    let _h = hooks();
    let size = Size::new(640, 360);
    let c = cfg(size, gop(15), RateControl::Crf(30), EncodePurpose::Proxy);
    mf::testing::hide_vendor_encoders(true);
    let opened = open_encoder(&c, &platform());
    let listed = MfEncoderBackend::dx12(None).encodes(VideoCodec::H264, None);
    let vendor = MfEncoderBackend::hardware(None).encodes(VideoCodec::H264, None);
    let mut s = match opened {
        Ok(s) => s,
        Err(e) => {
            mf::testing::hide_vendor_encoders(false);
            panic!("{e:?}");
        }
    };
    let run = (s.entry().name == "mf-dx12").then(|| encode(&mut s, &nv12_frames(size, 30)));
    mf::testing::hide_vendor_encoders(false);
    assert!(!vendor, "the hook hides the vendor's MFT");
    if !listed {
        skip("no AVC DX12 encoder MFT here");
        return;
    }
    let Some((packets, took)) = run else {
        hw_encoder_did_not_open(&format!("mf-dx12 did not open: {:?}", s.fell_back()));
        return;
    };
    assert_eq!(
        (s.entry().name, s.hw()),
        ("mf-dx12", true),
        "{:?}",
        s.fell_back()
    );
    assert_eq!(packets.len(), 30);
    assert!(packets[0].keyframe && nal_types(&packets[0].data).contains(&5));
    let mut r = reader(mux(s.config().unwrap(), size, &packets));
    for i in 0..30 {
        assert_eq!(
            read_id_y(&r.frame(i).unwrap().planes[0].data, 640, 360),
            Some(i as u32),
            "frame {i}"
        );
    }
    eprintln!("mf-dx12 proxy, 30 frames at 640×360 in {took:?}");
}

/// 6E Task 33: Microsoft's AVC DX12 encoder meets T5 at 1080p 8 Mb/s (the quality check's
/// settings) and at 960×540 2 Mb/s, frame ids exact.
#[test]
fn dx12_round_trip_t5() {
    let _h = hooks();
    for (size, bps) in [
        (Size::new(1920, 1080), 8_000_000),
        (Size::new(960, 540), 2_000_000),
    ] {
        let c = cfg(
            size,
            gop(15),
            RateControl::Vbr { bps },
            EncodePurpose::Qualify,
        );
        let Some(mut s) = open_only("mf-dx12", &c) else {
            return;
        };
        let input = nv12_frames(size, 60);
        let (packets, took) = encode(&mut s, &input);
        assert_eq!(s.entry().name, "mf-dx12", "{:?}", s.fell_back());
        assert_eq!(packets.len(), 60, "one packet a frame");
        let mut r = reader(mux(s.config().unwrap(), size, &packets));
        let (mut worst_psnr, mut worst_ssim) = (f64::INFINITY, f64::INFINITY);
        let (w, h) = (size.width as usize, size.height as usize);
        for (i, src) in input.iter().enumerate() {
            let f = r.frame(i).unwrap();
            assert_eq!(
                read_id_y(&f.planes[0].data, size.width, size.height),
                Some(i as u32)
            );
            let mut a = f.planes[0].data.clone();
            a.extend_from_slice(&f.planes[1].data);
            let mut b = src.planes[0].data.clone();
            b.extend_from_slice(&src.planes[1].data);
            worst_psnr = worst_psnr.min(psnr(&a, &b));
            if i % 10 == 0 {
                worst_ssim =
                    worst_ssim.min(ssim(&f.planes[0].data, &src.planes[0].data[..w * h], w));
            }
        }
        let fps = 60.0 / took.as_secs_f64();
        eprintln!(
            "mf-dx12 H.264 {}×{} at {} Mb/s: worst PSNR {worst_psnr:.2} dB, worst SSIM {worst_ssim:.4}, encode {fps:.0} fps",
            size.width,
            size.height,
            bps / 1_000_000
        );
        assert!(
            worst_psnr >= 38.0 && worst_ssim >= 0.97,
            "{worst_psnr:.2} dB, {worst_ssim:.4}"
        );
    }
}

/// Frame `i` of ±`amp` grain around mid grey, from `i` alone (an LCG seeded by the index): content
/// whose rate the encoder has to hold back.
fn grain_frame(size: Size, i: u32, amp: u32) -> RawFrame {
    let mut x = 0x2545_f491_u32 ^ i.wrapping_mul(0x9e37_79b9);
    let mut byte = move || {
        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (128 + (x >> 16) % (2 * amp + 1) - amp) as u8
    };
    let (w, h) = (size.width as usize, size.height as usize);
    let y = (0..w * h).map(|_| byte()).collect();
    let uv = (0..w * h.div_ceil(2)).map(|_| byte()).collect();
    RawFrame::nv12(size, y, uv)
}

/// `(profile_idc, level_idc)` of a session's `avcC` record, which must equal its SPS's.
fn record_level(s: &mut EncoderSession) -> (u8, u8) {
    let CodecConfig::Avc { avcc } = s.config().unwrap() else {
        panic!("not avcC")
    };
    assert_eq!(avcc[8] & 0x1f, 7, "the first parameter set is an SPS");
    assert_eq!(avcc[3], avcc[11], "the record's level is the SPS's");
    (avcc[1], avcc[3])
}

/// The MF encoders whose sessions open here for `c` (the GPU vendor's that does not is a notice,
/// #493), each as `(name, session)`.
fn each_export_encoder(c: &EncoderConfig) -> Vec<(&'static str, EncoderSession)> {
    (["mf-ms", "mf-hw", "mf-dx12"].into_iter())
        .filter_map(|name| open_only(name, c).map(|s| (name, s)))
        .collect()
}

/// The social template's stream for `fin_codecs::fit`: High, 1080 × 1920 (68 × 120 macroblocks),
/// one tick a frame at 30 fps.
fn social_shape() -> fit::Shape {
    fit::Shape {
        profile: fin_media::jobs::Profile::High,
        frame_mbs: 68 * 120,
        timescale: 30,
    }
}

/// The NAL length size of a session's stream: its `avcC` record's `lengthSizeMinusOne` + 1.
fn length_size(s: &mut EncoderSession) -> usize {
    let CodecConfig::Avc { avcc } = s.config().unwrap() else {
        panic!("not avcC")
    };
    usize::from(avcc[4] & 3) + 1
}

/// The access units of `packets` (one a frame at 30 fps, NAL lengths of `length` bytes) as
/// `fin_codecs::fit` takes them: NumBytesInNALunit summed over each one's NAL units.
fn access_units(packets: &[EncodedPacket], length: usize) -> Vec<fit::AccessUnit> {
    (packets.iter().enumerate())
        .map(|(i, p)| fit::AccessUnit {
            dts: i as i64,
            bits: 8 * fit::nal_bytes(&p.data, length),
        })
        .collect()
}

/// 6E Task 33 (Task 3's note on MaxBR): on each Media Foundation encoder here (Microsoft's MFT,
/// the GPU vendor's, the AVC DX12 one) an export's VBR H.264 signals the level the export
/// derives (`fit::h264_level`, ITU-T H.264 Table A-1) in its `avcC` record and its SPS: High 4.0
/// for 1080 × 1920 at 30 fps and 12 Mb/s, 5.1 for 2160p at 45 Mb/s. A proxy's own level is
/// printed.
#[test]
fn export_signals_its_level() {
    let _h = hooks();
    let social = Size::new(1080, 1920);
    let uhd = Size::new(3840, 2160);
    let level = fin_media::export::fit::h264_level(
        social,
        Rational::from_int(30),
        12_000_000,
        fin_media::jobs::Profile::High,
    )
    .unwrap();
    assert_eq!(level.idc, 40);
    let vbr = |bps| RateControl::Vbr { bps };
    let export = cfg(social, gop(30), vbr(12_000_000), EncodePurpose::Export);
    let mut seen = Vec::new();
    for (name, mut s) in each_export_encoder(&export) {
        assert_eq!(
            record_level(&mut s),
            (100, 40),
            "{name}: social is High 4.0"
        );
        let c = cfg(uhd, gop(30), vbr(45_000_000), EncodePurpose::Export);
        let master = open_only(name, &c).map(|mut s| record_level(&mut s));
        assert_eq!(
            master,
            Some((100, 51)),
            "{name}: 2160p at 45 Mb/s is High 5.1"
        );
        let c = cfg(social, gop(30), vbr(12_000_000), EncodePurpose::Proxy);
        let proxy = open_only(name, &c).map(|mut s| record_level(&mut s).1);
        eprintln!("{name}: social 4.0, master 5.1; a proxy's own level {proxy:?}");
        seen.push(name);
    }
    assert!(
        seen.contains(&"mf-ms"),
        "Microsoft's MFT at least: {seen:?}"
    );
}

/// 6E Task 33: five seconds of ±8 grain at the social template's 12 Mb/s fit High 4.0's own
/// reference decoder (25 Mb/s through 31.25 Mbit, `fin_codecs::fit::hrd`) on each MF encoder
/// and the session ends cleanly. The access units' MinCR limit and the first IDR's size are
/// printed, not asserted: on the Windows GPU bench the DX12 encoder's first IDR on this grain
/// is past 4.0's (measured), so such an export is written at 4.1, the level it fits (6E Task
/// 35, `LEVEL_RAISED`).
#[test]
fn export_on_light_grain_fits_its_level() {
    let _h = hooks();
    let social = Size::new(1080, 1920);
    let level = H264Level { idc: 40 };
    let c = cfg(
        social,
        gop(30),
        RateControl::Vbr { bps: 12_000_000 },
        EncodePurpose::Export,
    );
    let mut results = Vec::new();
    for (name, mut s) in each_export_encoder(&c) {
        let length = length_size(&mut s);
        let packets = encode_all(&mut s, 150, |i| grain_frame(social, i, 8));
        let f = packets
            .as_ref()
            .ok()
            .map(|p| fit::level_fit(&access_units(p, length), social_shape(), level));
        let idr = (packets.as_ref().ok())
            .and_then(|p| p.first())
            .map(|p| 8 * fit::nal_bytes(&p.data, length));
        eprintln!(
            "{name}: ±8 grain at 12 Mb/s: first IDR {:?} bits, worst second {:?} Mbit, within \
             4.0's decoder {:?}, past its MinCR {:?}, fits {:?}",
            idr,
            f.map(|f| f.worst_second as f64 / 1e6),
            f.map(|f| f.underflow.is_none()),
            f.and_then(|f| f.oversize),
            f.map(|f| (f.fits, f.smallest.map(|l| l.to_string())))
        );
        results.push((name, packets.map(|p| p.len()), f));
    }
    assert!(!results.is_empty(), "Microsoft's MFT at least");
    for (name, packets, f) in results {
        assert_eq!(packets.as_ref().ok(), Some(&150), "{name}: {packets:?}");
        assert!(f.is_some_and(|f| f.underflow.is_none()), "{name}: {f:?}");
    }
}

/// 6E Tasks 33 and 35 (owner decision 2026-11-28): an export's stream past the level its record
/// signals is measured on, whatever the encoder's rate settings made of it, to the smallest
/// level it fits. Five seconds of ±32 grain at 12 Mb/s on each MF encoder, measured as the
/// export's mux measures it (the record's own level and profile, `fin_codecs::fit::Measure`):
/// past 4.0 (raised by `hrd` or `minCr`), so either a level above 4.0 and at most 5.1, or, past
/// 5.1, `ENCODE_FAILED {reason: level}` with `fits: null` and a fix. The numbers depend on the
/// driver: printed, not asserted.
#[test]
fn export_on_heavy_grain_signals_the_level_it_fits() {
    let _h = hooks();
    let social = Size::new(1080, 1920);
    let c = cfg(
        social,
        gop(30),
        RateControl::Vbr { bps: 12_000_000 },
        EncodePurpose::Export,
    );
    let mut results = Vec::new();
    for (name, mut s) in each_export_encoder(&c) {
        let CodecConfig::Avc { avcc } = s.config().unwrap() else {
            panic!("{name}: not avcC")
        };
        let packets = encode_all(&mut s, 150, |i| grain_frame(social, i, 32)).unwrap();
        let mut m = fit::Measure::from_avcc(name, &avcc, 68 * 120, 30).unwrap();
        let r = (packets.iter().enumerate()).try_for_each(|(i, p)| m.sample(i as i64, &p.data));
        match &r {
            Ok(()) => eprintln!(
                "{name}: ±32 grain at 12 Mb/s fits {} (raised by {:?})",
                m.level(),
                m.raised_by()
            ),
            Err(e) => eprintln!("{name}: ±32 grain at 12 Mb/s: {} {}", e.code, e.details),
        }
        results.push((name, r, m));
    }
    assert!(!results.is_empty(), "Microsoft's MFT at least");
    for (name, r, m) in results {
        assert_eq!(m.signalled(), H264Level { idc: 40 }, "{name}");
        assert!(m.raised_by().is_some(), "{name}: past 4.0");
        match r {
            Ok(()) => {
                let l = m.level();
                assert!(l.idc > 40 && l.idc <= 51, "{name}: {l}");
            }
            Err(e) => {
                assert_eq!(
                    (e.code.as_str(), &e.details["reason"], &e.details["level"]),
                    ("ENCODE_FAILED", &"level".into(), &"4.0".into()),
                    "{name}: {e:?}"
                );
                assert!(e.details["fits"].is_null(), "{name}: {e:?}");
                assert_eq!(e.details["ceiling"], "5.1", "{name}: {e:?}");
                assert!(
                    e.fix.as_deref().unwrap_or("").contains("av1-web"),
                    "{name}: {e:?}"
                );
            }
        }
    }
}

/// The SPS and PPS of an `avcC` record (ISO/IEC 14496-15 §5.3.3.1), in its order.
fn avcc_sets(config: &CodecConfig) -> Vec<Vec<u8>> {
    let CodecConfig::Avc { avcc } = config else {
        panic!("not avcC: {config:?}")
    };
    let mut out = Vec::new();
    let mut at = 6;
    let read = |at: &mut usize, n: usize, out: &mut Vec<Vec<u8>>| {
        for _ in 0..n {
            let len = usize::from(u16::from_be_bytes([avcc[*at], avcc[*at + 1]]));
            out.push(avcc[*at + 2..*at + 2 + len].to_vec());
            *at += 2 + len;
        }
    };
    read(&mut at, usize::from(avcc[5] & 0x1f), &mut out);
    let pps = usize::from(avcc[at]);
    at += 1;
    read(&mut at, pps, &mut out);
    out
}

/// 6E Task 33: Microsoft's AVC DX12 encoder's record is its stream's own (a primer frame's, as
/// VideoToolbox's): every SPS and PPS the stream carries in band is byte-equal to one of the
/// `avcC` record's, the first in-band SPS is the record's SPS, and 60 frames of an export encode
/// with no `configChanged`.
#[test]
fn dx12_record_is_the_streams_parameter_sets() {
    let _h = hooks();
    let size = Size::new(1920, 1080);
    let c = cfg(
        size,
        gop(15),
        RateControl::Vbr { bps: 8_000_000 },
        EncodePurpose::Export,
    );
    mf::testing::log_parameter_sets(true);
    let Some(mut s) = open_only("mf-dx12", &c) else {
        mf::testing::log_parameter_sets(false);
        return;
    };
    let record = avcc_sets(&s.config().unwrap());
    let input = nv12_frames(size, 60);
    let r = encode_all(&mut s, 60, |i| input[i as usize].clone());
    let seen = mf::testing::log_parameter_sets(false);
    let packets = r.unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!((s.entry().name, packets.len()), ("mf-dx12", 60));
    assert!(!seen.is_empty(), "the stream carries its sets in band");
    for set in &seen {
        assert!(
            record.contains(set),
            "in band {set:02x?} not in the record {record:02x?}"
        );
    }
    assert_eq!(seen[0], record[0], "the stream's first SPS is the record's");
    eprintln!(
        "mf-dx12: record {} sets, {} in band, all equal",
        record.len(),
        seen.len()
    );
}

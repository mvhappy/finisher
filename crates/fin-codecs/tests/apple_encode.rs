//! VideoToolbox encode (plan 6B-1 Task 5, spec §13.2 T5, §13.5): H.264 round trips through
//! VideoToolbox decode at the T5 bar, GOPs closed and bounded (read back from `stss`),
//! intra-only on request, HEVC only for test fixtures (the policy refuses it otherwise), class
//! `os`, typed failures and `ENCODER_HUNG`'s fallback onto VideoToolbox. Measurements are
//! printed (`--nocapture`). A machine without the encoder skips with a notice;
//! `FIN_REQUIRE_PLATFORM_CODECS=1` makes that a failure.

#![cfg(target_os = "macos")]

use std::io::Cursor;
use std::sync::Arc;
use std::time::{Duration, Instant};

use fin_codecs::apple::VideoToolboxEncoderBackend;
use fin_codecs::fixture::{ClipSpec, encode_all, fixture_config, pattern_clip, timing};
use fin_codecs::testing::fake::{EncodeBehaviour, FakeEncoderBackend};
use fin_codecs::{
    DecoderConfig, EncodedPacket, EncoderBackend, EncoderConfig, EncoderSession, FallbackReason,
    FrameReader, Gop, ProbeResult, RateControl, RawFrame, open_decoder, open_encoder,
};
use fin_container::{CodecConfig, Demuxer, Limits, Mp4Options, Mp4Writer, VideoTrackConfig};
use fin_core::{CoreError, Rational};
use fin_media::backend::{EncodePurpose, VendorClass, encoder_allowed};
use fin_media::jobs::Profile;
use fin_media::testing::{pattern, read_id_y};
use fin_media::{ColourTags, Matrix, PixelFormat, Primaries, Rotation, Size, Transfer, VideoCodec};

/// A platform feature this machine lacks: a notice, or a failure on validation hosts.
fn skip(what: &str) {
    assert!(
        std::env::var("FIN_REQUIRE_PLATFORM_CODECS").as_deref() != Ok("1"),
        "FIN_REQUIRE_PLATFORM_CODECS=1 but {what}"
    );
    eprintln!("notice: {what}; skipped");
}

fn cfg(
    codec: VideoCodec,
    size: Size,
    gop: Gop,
    rc: RateControl,
    purpose: EncodePurpose,
) -> EncoderConfig {
    EncoderConfig {
        codec,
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

/// An open VideoToolbox session for `c`, or `None` (skipped) when this machine has none.
fn open(c: &EncoderConfig) -> Option<EncoderSession> {
    match open_encoder(c, &ProbeResult::platform()) {
        Ok(s) => Some(s),
        Err(e) if e.code == "CODEC_UNAVAILABLE" => {
            skip(&format!("no VideoToolbox {:?} encoder here ({e})", c.codec));
            None
        }
        Err(e) => panic!("{e:?}"),
    }
}

/// NV12 pattern frames (what the proxy pipeline sends a hardware encoder).
fn nv12_frames(size: Size, n: u32) -> Vec<RawFrame> {
    (0..n)
        .map(|i| {
            let p = pattern(i, size.width, size.height, 7);
            let uv = p.u.iter().zip(&p.v).flat_map(|(&u, &v)| [u, v]).collect();
            RawFrame::nv12(size, p.y, uv)
        })
        .collect()
}

/// Encodes `frames` and returns the packets and the wall time spent encoding.
fn encode(s: &mut EncoderSession, frames: &[RawFrame]) -> (Vec<EncodedPacket>, Duration) {
    let t = Instant::now();
    let packets = encode_all(s, frames.len() as u32, |i| frames[i as usize].clone()).unwrap();
    (packets, t.elapsed())
}

/// The packets as a CFR MP4 (in output order, which is presentation order without B-frames).
fn mux(config: CodecConfig, size: Size, packets: &[EncodedPacket]) -> Vec<u8> {
    mux_tagged(config, size, packets, ColourTags::BT709)
}

/// [`mux`] with `colour` in the `colr` box (none when unknown).
fn mux_tagged(
    config: CodecConfig,
    size: Size,
    packets: &[EncodedPacket],
    colour: ColourTags,
) -> Vec<u8> {
    let (timescale, tick) = timing(Rational::from_int(30));
    let mut w = Mp4Writer::new(Cursor::new(Vec::new()), Mp4Options::default()).unwrap();
    let track = w
        .add_video(VideoTrackConfig {
            config,
            coded: size,
            timescale,
            rotation: Rotation::R0,
            pixel_aspect: Rational::from_int(1),
            colour,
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

/// Mean SSIM of two luma planes of `width`, in 8×8 windows stepped by 4 (Wang et al. 2004,
/// uniform window, `K1` 0.01, `K2` 0.03, `L` 255).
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
    FrameReader::open(
        Cursor::new(file),
        &Limits::default(),
        &ProbeResult::platform(),
    )
    .unwrap()
}

/// Every sample's sync flag (`stss`) after muxing.
fn sync_samples(file: &[u8]) -> Vec<bool> {
    let d = Demuxer::open(Cursor::new(file.to_vec()), &Limits::default()).unwrap();
    let t = d.video().unwrap();
    (0..t.sample_count())
        .map(|n| t.sample(n).unwrap().keyframe)
        .collect()
}

/// The H.264 NAL unit types of a sample (4-byte lengths).
fn nal_types(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut at = 0;
    while at + 4 <= data.len() {
        let len = u32::from_be_bytes(data[at..at + 4].try_into().unwrap()) as usize;
        out.push(data[at + 4] & 0x1f);
        at += 4 + len;
    }
    out
}

/// Encodes the pattern under `c` (H.264), decodes it with VideoToolbox (Task 4), checks every
/// frame comes back with its id and returns (bytes, worst PSNR over Y, U and V, worst SSIM over
/// Y, encode fps).
fn measure(c: &EncoderConfig, frames: u32) -> Option<(usize, f64, f64, f64)> {
    let size = c.size;
    let mut s = open(c)?;
    let input = nv12_frames(size, frames);
    let (packets, took) = encode(&mut s, &input);
    assert_eq!(packets.len(), frames as usize, "one packet a frame");
    let before = s.config().unwrap();
    let CodecConfig::Avc { avcc } = &before else {
        panic!("avcC, got {before:?}")
    };
    assert_eq!(avcc[1], 100, "H.264 High (profile_idc 100)");
    let bytes = packets.iter().map(|p| p.data.len()).sum();
    let file = mux(before, size, &packets);
    let mut r = reader(file);
    assert_eq!(r.backend().0, "videotoolbox");
    assert_eq!(r.table().len(), frames as usize);
    let (mut worst_psnr, mut worst_ssim) = (f64::INFINITY, f64::INFINITY);
    for (i, src) in input.iter().enumerate() {
        let f = r.frame(i).unwrap();
        assert_eq!((f.format, f.size), (PixelFormat::Nv12, size));
        let (w, h) = (size.width as usize, size.height as usize);
        let y: Vec<u8> = (0..h as u32)
            .flat_map(|row| f.planes[0].row(row, 1).to_vec())
            .collect();
        let uv: Vec<u8> = (0..h.div_ceil(2) as u32)
            .flat_map(|row| f.planes[1].row(row, 2).to_vec())
            .collect();
        assert_eq!(
            read_id_y(&y, size.width, size.height),
            Some(i as u32),
            "frame {i}"
        );
        let mut a = y.clone();
        a.extend_from_slice(&uv);
        let mut b = src.planes[0].data.clone();
        b.extend_from_slice(&src.planes[1].data);
        worst_psnr = worst_psnr.min(psnr(&a, &b));
        if i % 10 == 0 {
            worst_ssim = worst_ssim.min(ssim(&y, &src.planes[0].data[..w * h], w));
        }
    }
    let fps = f64::from(frames) / took.as_secs_f64();
    Some((bytes, worst_psnr, worst_ssim, fps))
}

/// Encodes the pattern at `size` and `bps` and checks T5 (spec §13.2): every frame back with
/// its id, PSNR ≥ 38 dB over Y, U and V, SSIM ≥ 0.97 over Y. Returns (PSNR, SSIM, encode fps).
fn round_trip(size: Size, bps: u32, frames: u32) -> Option<(f64, f64, f64)> {
    let c = cfg(
        VideoCodec::H264,
        size,
        gop(15),
        RateControl::Vbr { bps },
        EncodePurpose::Proxy,
    );
    let (_, worst_psnr, worst_ssim, fps) = measure(&c, frames)?;
    eprintln!(
        "H.264 {}×{} at {} Mb/s: worst PSNR {worst_psnr:.2} dB, worst SSIM {worst_ssim:.4}, \
         encode {fps:.0} fps ({:.1}× real time at 30 fps)",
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
fn h264_round_trip_t5() {
    let Some(_) = round_trip(Size::new(1920, 1080), 8_000_000, 60) else {
        return;
    };
    round_trip(Size::new(960, 540), 2_000_000, 60);
}

/// Pseudo-random NV12 grain (an LCG over every byte, `128 ± amp`, new every frame): ±16 takes a
/// 12 Mb/s session past 18 Mb/s in its first second when nothing limits it, yet VideoToolbox's
/// highest QP carries it in well under 1 Mb/s. Full-range noise does not fit 18 Mb/s at any QP
/// (82 Mb/s at QP 51 at 1080 × 1920), and from ±32 VideoToolbox's first frames, encoded before
/// its rate control has seen the content, pass the limit alone (41 Mb/s measured).
fn grain_frames(size: Size, n: u32, amp: u32) -> Vec<RawFrame> {
    let mut x = 0x2545_f491_u32;
    let mut byte = move || {
        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (128 + (x >> 16) % (2 * amp + 1) - amp) as u8
    };
    let (w, h) = (size.width as usize, size.height as usize);
    (0..n)
        .map(|_| {
            let y = (0..w * h).map(|_| byte()).collect();
            let uv = (0..w * h.div_ceil(2)).map(|_| byte()).collect();
            RawFrame::nv12(size, y, uv)
        })
        .collect()
}

/// 6E Task 20: an export's session signals the level the export derives (`fit::h264_level` of
/// its size, rate and bitrate, ITU-T H.264 Table A-1) in its `avcC` record and SPS, not
/// VideoToolbox's auto level: 4.0 for 1080 × 1920 at 30 fps and 12 Mb/s, 5.1 for 2160p at 45
/// Mb/s, and 3.0, the lowest VideoToolbox names, for a frame that needs less. A frame past 5.2,
/// the highest it names, is refused typed before the session starts. A proxy keeps the auto
/// level (printed). Every one-second window of an export stays within its data-rate limit
/// (`fit::h264_peak`: 1.5 × the average, never past the level's MaxBR) on grain the limit has
/// to hold back ([`grain_frames`]; the same session without the limit is printed).
#[test]
fn export_signals_its_level_and_caps_its_rate() {
    let record = |size, bps, purpose| -> Option<(u8, u8)> {
        let c = cfg(
            VideoCodec::H264,
            size,
            gop(30),
            RateControl::Vbr { bps },
            purpose,
        );
        let mut s = open(&c)?;
        let CodecConfig::Avc { avcc } = s.config().unwrap() else {
            panic!("not avcC")
        };
        assert_eq!(avcc[8] & 0x1f, 7, "the first parameter set is an SPS");
        assert_eq!(avcc[3], avcc[11], "the record's level is the SPS's");
        Some((avcc[1], avcc[3]))
    };
    let social = Size::new(1080, 1920);
    let Some(got) = record(social, 12_000_000, EncodePurpose::Export) else {
        return;
    };
    assert_eq!(got, (100, 40), "social: High 4.0");
    let uhd = Size::new(3840, 2160);
    assert_eq!(
        record(uhd, 45_000_000, EncodePurpose::Export),
        Some((100, 51))
    );
    let small = Size::new(320, 180);
    assert_eq!(
        record(small, 1_000_000, EncodePurpose::Export),
        Some((100, 30))
    );
    let proxy = record(social, 12_000_000, EncodePurpose::Proxy).unwrap();
    eprintln!("a proxy's auto level at 1080 × 1920, 12 Mb/s: {}", proxy.1);
    // 2160p at 120 fps: 3,888,000 macroblocks a second, past 5.2's 2,073,600 (level 6.0).
    let mut fast = cfg(
        VideoCodec::H264,
        uhd,
        gop(120),
        RateControl::Vbr { bps: 45_000_000 },
        EncodePurpose::Export,
    );
    fast.rate = Rational::from_int(120);
    let e = open_encoder(&fast, &ProbeResult::platform()).err().unwrap();
    assert_eq!(
        (e.code.as_str(), &e.details["reason"], &e.details["level"]),
        ("ENCODE_FAILED", &"level".into(), &"6.0".into()),
        "{e:?}"
    );
    // The peak: every 30-frame window of 60 grain frames within 18 Mb/s, and the same grain
    // past it without the limit (a proxy), so the row fails if the limit does nothing.
    const PEAK: u64 = 18_000_000;
    let bps = 12_000_000u32;
    let grain = grain_frames(social, 60, 16);
    let worst = |purpose| {
        let c = cfg(
            VideoCodec::H264,
            social,
            gop(30),
            RateControl::Vbr { bps },
            purpose,
        );
        let mut s = open(&c).unwrap();
        let (packets, _) = encode(&mut s, &grain);
        let bits: Vec<u64> = packets.iter().map(|p| 8 * p.data.len() as u64).collect();
        let worst = bits.windows(30).map(|w| w.iter().sum::<u64>()).max();
        worst.unwrap()
    };
    let (worst, unlimited) = (worst(EncodePurpose::Export), worst(EncodePurpose::Proxy));
    eprintln!(
        "12 Mb/s on grain: worst one-second window {:.2} Mb/s (limit 18), {:.2} without it",
        worst as f64 / 1e6,
        unlimited as f64 / 1e6
    );
    assert!(worst <= PEAK, "{worst} bit/s in one second");
    assert!(
        unlimited > PEAK,
        "{unlimited} bit/s in one second without the limit: the grain never needs it"
    );
}

/// #249: the level's own limit, not Finisher's 1.5 × window. On ±32 grain VideoToolbox's first
/// frames pass the one-second `DataRateLimits` (they are encoded before its rate control has
/// seen the content), so an export at 1080 × 1920, 30 fps, 12 Mb/s (High 4.0) is checked
/// against the level's hypothetical reference decoder instead (ITU-T H.264 Annex C, VBR): the
/// coded picture buffer of High 4.0 (MaxCPB 25,000 × 1.25 = 31.25 Mbit) fills at its MaxBR (25
/// Mb/s) from the start, waits the full buffer's delay (1.25 s) before the first removal, then
/// removes each access unit at its frame time; no access unit may be missing from it when it is
/// removed (an underflow: the stream is not level 4.0).
#[test]
fn export_on_heavy_grain_fits_the_level_hrd() {
    const MAX_BR: f64 = 25_000_000.0;
    const CPB: f64 = 31_250_000.0;
    // Ten seconds, so the buffer is seen to refill after the first frames (made per index:
    // `encode_all` may start again from the first frame).
    const FRAMES: u32 = 300;
    let social = Size::new(1080, 1920);
    let c = cfg(
        VideoCodec::H264,
        social,
        gop(30),
        RateControl::Vbr { bps: 12_000_000 },
        EncodePurpose::Export,
    );
    let Some(mut s) = open(&c) else {
        return;
    };
    let packets = encode_all(&mut s, FRAMES, |i| grain_frame(social, i, 32)).unwrap();
    assert_eq!(packets.len(), FRAMES as usize, "one access unit a frame");
    assert!(
        packets.windows(2).all(|w| w[0].pts < w[1].pts),
        "decoding order is presentation order (no B-frames)"
    );
    let bits: Vec<f64> = packets.iter().map(|p| 8.0 * p.data.len() as f64).collect();
    let seconds: Vec<f64> = bits
        .chunks(30)
        .map(|c| c.iter().sum::<f64>() / 1e6)
        .collect();
    let (delay, frame) = (CPB / MAX_BR, 1.0 / 30.0);
    // VBR: arrival at MaxBR whenever the buffer has room; `fill` is the buffer before each
    // removal; the least it held after one, and at which access unit.
    let (mut fill, mut at, mut low) = (0.0f64, 0.0f64, (f64::MAX, 0usize));
    for (i, b) in bits.iter().enumerate() {
        let remove = delay + i as f64 * frame;
        fill = (fill + (remove - at) * MAX_BR).min(CPB);
        at = remove;
        assert!(
            fill >= *b,
            "access unit {i} ({b} bits) underflows the CPB holding {fill:.0} bits; seconds (Mbit): {seconds:.2?}"
        );
        fill -= b;
        if fill < low.0 {
            low = (fill, i);
        }
    }
    eprintln!(
        "±32 grain at 12 Mb/s, Mbit per second: {seconds:.2?}; CPB low {:.2} of {:.2} Mbit at access unit {}, {:.2} after the last",
        low.0 / 1e6,
        CPB / 1e6,
        low.1,
        fill / 1e6
    );
    // The buffer recovered: the low point is behind it, not cut off by the end of the clip.
    let last = *seconds.last().unwrap();
    assert!(
        last * 1e6 <= MAX_BR && low.1 < bits.len() - 30,
        "the stream still drains the CPB in its last second ({last:.2} Mbit, low at {})",
        low.1
    );
    // 6E Task 35: the export's mux measures it as a whole (each level's decoder and MinCR) and
    // writes the smallest level it fits, at most 5.1; printed, as the driver decides it.
    let fin_container::CodecConfig::Avc { avcc } = s.config().unwrap() else {
        panic!("not avcC");
    };
    let mut m = fin_codecs::fit::Measure::from_avcc("videotoolbox", &avcc, 68 * 120, 30).unwrap();
    for (i, p) in packets.iter().enumerate() {
        m.sample(i as i64, &p.data).unwrap();
    }
    eprintln!(
        "±32 grain at 12 Mb/s: signals {}, fits {} (raised by {:?})",
        m.signalled(),
        m.level(),
        m.raised_by()
    );
    assert!(m.level() >= m.signalled());
}

/// Frame `i` of [`grain_frames`]-like grain, from `i` alone (an LCG seeded by the index).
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

/// 6E Task 34 (OD4): whether this Mac's VideoToolbox gives a software H.264 encoder for an
/// export, asked with hardware disabled (`EnableHardwareAcceleratedVideoEncoder = false`) and
/// confirmed by the session's `UsingHardwareAcceleratedVideoEncoder`, and that the capability
/// answer agrees with it. **Recorded on macOS arm64** (Apple M4, macOS 27, 2026-11-25): it does
/// not; the software-held session is refused (`ENCODE_FAILED {reason: hardwareSession}`) and the
/// answer lists VideoToolbox's H.264 encoder as hardware only, so an unqualified or `software`
/// H.264 export there is refused (`media_render_platform.rs` `software_template_on_macos`;
/// spec 6 §6.1). Where the OS does give a software session, the answer must list VideoToolbox
/// H.264 with `hw: false` for a `software` template to take it; a Mac where hardware and a
/// software hold both work would list only the hardware row today, and this test fails there
/// rather than pass a refusal off as the finding.
#[test]
fn vt_software_encoder_found_or_recorded() {
    let report = fin_codecs::probe::capabilities();
    let rows: Vec<bool> = (report.encoders.iter())
        .filter(|e| e.backend == "videotoolbox" && e.codec == VideoCodec::H264)
        .map(|e| e.hw)
        .collect();
    if rows.is_empty() {
        return skip("no VideoToolbox H.264 encoder here");
    }
    let held = VideoToolboxEncoderBackend
        .software()
        .expect("VideoToolbox has a software-held mode");
    let c = cfg(
        VideoCodec::H264,
        Size::new(1920, 1080),
        gop(30),
        RateControl::Vbr { bps: 8_000_000 },
        EncodePurpose::Export,
    );
    match open_encoder(&c, &ProbeResult::new(Vec::new(), vec![held])) {
        Ok(s) => {
            assert!(!s.hw(), "a software-held session is software");
            eprintln!("found: VideoToolbox gives a software H.264 session here");
            assert!(
                rows.contains(&false),
                "VideoToolbox gives a software H.264 session here, but the capability answer \
                 lists it only as hardware ({rows:?}): a `software` template cannot take it \
                 (6E Task 34's software row for a Mac with both)"
            );
        }
        Err(e) if e.code == "ENCODE_FAILED" && e.details["reason"] == "hardwareSession" => {
            eprintln!(
                "recorded: VideoToolbox gives no software H.264 session here (the hold refused \
                 a hardware one: {e}); the answer lists it as {rows:?} (hw)"
            );
            assert_eq!(
                rows,
                [true],
                "no software VideoToolbox H.264 row in the answer"
            );
        }
        Err(e) => panic!("{e:?}"),
    }
}

/// 6E Batch J review (VideoToolbox session mode): the software-held backend (an export the
/// plan takes as software) opens with hardware disabled and either refuses a hardware session
/// (`ENCODE_FAILED {reason: hardwareSession}`) or its session is software
/// (`UsingHardwareAcceleratedVideoEncoder` false after the primer); an export's level and
/// `DataRateLimits` are accepted, and every frame decodes back with its id.
#[test]
fn vt_software_hold_is_software() {
    let held = VideoToolboxEncoderBackend
        .software()
        .expect("VideoToolbox has a software-held mode");
    assert_eq!(held.entry().name, "videotoolbox");
    assert!(!held.hw(), "held to software");
    let size = Size::new(1920, 1080);
    let bps = 8_000_000;
    let c = cfg(
        VideoCodec::H264,
        size,
        gop(30),
        RateControl::Vbr { bps },
        EncodePurpose::Export,
    );
    let only = ProbeResult::new(Vec::new(), vec![held]);
    let mut s = match open_encoder(&c, &only) {
        Ok(s) => s,
        Err(e) if e.code == "CODEC_UNAVAILABLE" => {
            return skip(&format!(
                "no VideoToolbox software H.264 encoder here ({e})"
            ));
        }
        // Measured on macOS arm64 (2026-11-20): with hardware disabled, VideoToolbox still
        // gives a hardware H.264 session for this export; the hold refuses it, typed, and never
        // hands it back (OD4 holds; recorded by `vt_software_encoder_found_or_recorded`).
        Err(e) if e.code == "ENCODE_FAILED" && e.details["reason"] == "hardwareSession" => {
            // The expected outcome there, not a missing feature: no skip under
            // FIN_REQUIRE_PLATFORM_CODECS.
            eprintln!(
                "notice: VideoToolbox gives no software session here; the hold refused it ({e})"
            );
            return;
        }
        Err(e) => panic!("{e:?}"),
    };
    assert!(!s.hw(), "the session is software");
    let CodecConfig::Avc { avcc } = s.config().unwrap() else {
        panic!("not avcC")
    };
    let level = fin_media::export::fit::h264_level(
        size,
        Rational::from_int(30),
        bps,
        fin_media::jobs::Profile::High,
    )
    .unwrap();
    assert_eq!(avcc[1], 100, "H.264 High");
    assert_eq!(
        avcc[3],
        level.idc.max(30),
        "the export's level is signalled"
    );
    let input = nv12_frames(size, 30);
    let (packets, took) = encode(&mut s, &input);
    assert!(!s.hw(), "still software after the frames");
    assert_eq!(packets.len(), input.len(), "one packet a frame");
    let file = mux(s.config().unwrap(), size, &packets);
    let mut r = reader(file);
    for i in 0..input.len() {
        let f = r.frame(i).unwrap();
        let y: Vec<u8> = (0..size.height)
            .flat_map(|row| f.planes[0].row(row, 1).to_vec())
            .collect();
        assert_eq!(
            read_id_y(&y, size.width, size.height),
            Some(i as u32),
            "frame {i}"
        );
    }
    eprintln!(
        "VideoToolbox held to software: 1080p30 at 8 Mb/s, {:.0} fps",
        input.len() as f64 / took.as_secs_f64()
    );
}

/// The record VideoToolbox's first real sample carries equals the one taken before any frame
/// (the primer): `config()` is right whenever it is asked.
#[test]
fn config_is_known_before_the_first_frame() {
    let size = Size::new(640, 360);
    let c = cfg(
        VideoCodec::H264,
        size,
        gop(15),
        RateControl::Crf(30),
        EncodePurpose::Proxy,
    );
    let Some(mut s) = open(&c) else { return };
    let t = Instant::now();
    let before = s.config().unwrap();
    let (packets, _) = encode(&mut s, &nv12_frames(size, 5));
    assert_eq!(s.config().unwrap(), before);
    assert!(packets[0].keyframe, "the stream starts with a keyframe");
    assert!(nal_types(&packets[0].data).contains(&5), "an IDR");
    eprintln!("config asked and 5 frames encoded in {:?}", t.elapsed());
}

/// Keyframes come at most every `key_every_frames` (`stss`, read back after muxing), the first
/// sample is one, every keyframe is an IDR (closed: nothing before it is referenced) and a
/// decoder started at any keyframe reads its GOP back.
#[test]
fn gop_is_closed_and_bounded() {
    let size = Size::new(640, 360);
    let every = 15;
    let c = cfg(
        VideoCodec::H264,
        size,
        gop(every),
        RateControl::Crf(30),
        EncodePurpose::Proxy,
    );
    let Some(mut s) = open(&c) else { return };
    // No forced keyframes: the encoder's own placement is under test.
    let (packets, _) = encode(&mut s, &nv12_frames(size, 100));
    let file = mux(s.config().unwrap(), size, &packets);
    let sync = sync_samples(&file);
    assert_eq!(sync.len(), 100);
    let keys: Vec<usize> = (0..sync.len()).filter(|&i| sync[i]).collect();
    eprintln!("keyframes at {keys:?}");
    assert_eq!(keys[0], 0);
    let mut bounds = keys.clone();
    bounds.push(sync.len());
    assert!(
        bounds.windows(2).all(|w| w[1] - w[0] <= every as usize),
        "keyframe spacing above {every}: {keys:?}"
    );
    assert!(
        keys.len() > 1 && keys.len() < 100,
        "a GOP, not intra-only: {keys:?}"
    );
    for (i, p) in packets.iter().enumerate() {
        let idr = nal_types(&p.data).contains(&5);
        assert_eq!(
            idr, sync[i],
            "frame {i}: an IDR exactly at each sync sample"
        );
    }
    let d = Demuxer::open(Cursor::new(file.clone()), &Limits::default()).unwrap();
    let t = d.video().cloned().unwrap();
    let mut d = d;
    let mut buf = Vec::new();
    for w in bounds.windows(2) {
        let mut dec = open_decoder(&DecoderConfig::new(&t), &ProbeResult::platform()).unwrap();
        let mut ids = Vec::new();
        for n in w[0]..w[1] {
            d.read_sample(t.track, n as u32, &mut buf).unwrap();
            dec.send(&buf, n as i64).unwrap();
            while let Some(f) = dec.receive().unwrap() {
                ids.push(read_id_y(&f.planes[0].data, size.width, size.height));
            }
        }
        dec.finish().unwrap();
        while let Some(f) = dec.receive().unwrap() {
            ids.push(read_id_y(&f.planes[0].data, size.width, size.height));
        }
        let want: Vec<_> = (w[0] as u32..w[1] as u32).map(Some).collect();
        assert_eq!(ids, want, "the GOP at {} alone", w[0]);
    }
}

/// `intra_only` makes every frame an IDR sync sample; the speed is what Decision 8's 540p rule
/// (all-intra at ≥ 8× real time) is measured against.
#[test]
fn intra_only_when_asked() {
    for (size, bps) in [
        (Size::new(960, 540), 6_000_000),
        (Size::new(1920, 1080), 20_000_000),
    ] {
        let g = Gop {
            intra_only: true,
            ..gop(15)
        };
        let c = cfg(
            VideoCodec::H264,
            size,
            g,
            RateControl::Vbr { bps },
            EncodePurpose::Proxy,
        );
        let Some(mut s) = open(&c) else { return };
        let frames = nv12_frames(size, 60);
        let (packets, took) = encode(&mut s, &frames);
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
            "intra-only H.264 {}×{}: {fps:.0} fps ({:.1}× real time at 30 fps)",
            size.width,
            size.height,
            fps / 30.0
        );
    }
}

/// HEVC: the policy (not VideoToolbox's backend) refuses it for proxies and exports; a test
/// fixture gets Main and Main 10 clips that decode back.
#[test]
fn hevc_fixture_only_with_testing_feature() {
    let size = Size::new(320, 180);
    for purpose in [
        EncodePurpose::Proxy,
        EncodePurpose::Export,
        EncodePurpose::QaRender,
    ] {
        let c = cfg(
            VideoCodec::Hevc,
            size,
            gop(10),
            RateControl::Crf(30),
            purpose,
        );
        let e = open_encoder(&c, &ProbeResult::platform())
            .err()
            .expect("refused");
        let policy = encoder_allowed(VendorClass::Os, VideoCodec::Hevc, purpose).unwrap_err();
        assert_eq!(
            e,
            policy.to_error("videotoolbox"),
            "{purpose:?}: the policy's own refusal"
        );
        assert_eq!(e.details["reason"], "hevcBuiltIn");
    }
    // The backend itself claims HEVC for any purpose: the policy alone refuses it.
    assert!(VideoToolboxEncoderBackend.encodes(VideoCodec::Hevc, None));
    for profile in [None, Some(Profile::Main10)] {
        let spec = ClipSpec {
            codec: VideoCodec::Hevc,
            profile,
            frames: 20,
            keyint: 10,
            ..ClipSpec::default()
        };
        let c = fixture_config(&spec, VideoCodec::Hevc);
        assert_eq!(c.purpose, EncodePurpose::TestFixture);
        let Some(mut s) = open(&c) else { return };
        assert_eq!(s.entry().name, "videotoolbox");
        assert!(matches!(s.config(), Ok(CodecConfig::Hevc { .. })));
        drop(s);
        let mut r = reader(pattern_clip(&spec).unwrap());
        let want = if profile.is_some() {
            PixelFormat::P010
        } else {
            PixelFormat::Nv12
        };
        for i in 0..20 {
            let f = r.frame(i).unwrap();
            assert_eq!(f.format, want, "{profile:?}");
            let y: Vec<u8> = match f.format {
                PixelFormat::P010 => f.planes[0].data.chunks(2).map(|s| s[1]).collect(),
                _ => f.planes[0].data.clone(),
            };
            assert_eq!(
                read_id_y(&y, 320, 180),
                Some(i as u32),
                "{profile:?} frame {i}"
            );
        }
    }
}

/// The platform's encoders are VideoToolbox (H.264, HEVC) then SVT-AV1; an H.264 proxy is
/// VideoToolbox's, class `os`, hardware, with no fallback; AV1 stays SVT-AV1's.
#[test]
fn encoder_records_class_os() {
    let p = ProbeResult::platform();
    let names: Vec<_> = p.encoders().iter().map(|e| e.entry().name).collect();
    assert_eq!(names, ["videotoolbox", "svt-av1"]);
    let size = Size::new(320, 180);
    let c = cfg(
        VideoCodec::H264,
        size,
        gop(15),
        RateControl::Crf(30),
        EncodePurpose::Proxy,
    );
    let Some(s) = open(&c) else { return };
    assert_eq!(s.entry().name, "videotoolbox");
    assert_eq!(s.entry().class, VendorClass::Os);
    assert!(s.hw());
    assert!(s.fell_back().is_empty());
    let av1 = cfg(
        VideoCodec::Av1,
        size,
        gop(15),
        RateControl::Crf(40),
        EncodePurpose::Proxy,
    );
    assert_eq!(open_encoder(&av1, &p).unwrap().entry().name, "svt-av1");
}

fn assert_failed(e: &CoreError, reason: &str) {
    assert_eq!(e.code, "ENCODE_FAILED", "{e:?}");
    assert_eq!(e.details["backend"], "videotoolbox", "{e:?}");
    assert_eq!(e.details["reason"], reason, "{e:?}");
}

/// A configuration VideoToolbox cannot take, or a frame that does not fit it, is a typed
/// `ENCODE_FAILED`, never a panic or a hang; a profile it does not claim is `CODEC_UNAVAILABLE`.
#[test]
fn bad_config_is_typed() {
    let size = Size::new(320, 180);
    let ok = cfg(
        VideoCodec::H264,
        size,
        gop(15),
        RateControl::Crf(30),
        EncodePurpose::Proxy,
    );
    let Some(mut s) = open(&ok) else { return };
    let tiny = EncoderConfig {
        size: Size::new(8, 8),
        ..ok.clone()
    };
    assert_failed(
        &open_encoder(&tiny, &ProbeResult::platform()).err().unwrap(),
        "size",
    );
    let rate = EncoderConfig {
        rate: Rational::new(30, 0).unwrap_or(Rational::from_int(0)),
        ..ok.clone()
    };
    assert_failed(
        &open_encoder(&rate, &ProbeResult::platform()).err().unwrap(),
        "rate",
    );
    let main10 = EncoderConfig {
        profile: Some(Profile::Main10),
        ..ok.clone()
    };
    let e = open_encoder(&main10, &ProbeResult::platform())
        .err()
        .unwrap();
    assert_eq!(e.code, "CODEC_UNAVAILABLE");
    // A frame of another size, then one whose planes are short.
    let other = nv12_frames(Size::new(640, 360), 1).remove(0);
    let e = s.send(other, 0, false).and_then(|_| {
        loop {
            match s.receive()? {
                fin_codecs::Output::Pending => std::thread::sleep(Duration::from_millis(1)),
                o => break Ok(o),
            }
        }
    });
    assert_failed(&e.expect_err("refused"), "frame");
    let Some(mut s) = open(&ok) else { return };
    let mut short = nv12_frames(size, 1).remove(0);
    short.planes[1].data.truncate(10);
    let e = s.send(short, 0, false).and_then(|_| {
        loop {
            match s.receive()? {
                fin_codecs::Output::Pending => std::thread::sleep(Duration::from_millis(1)),
                o => break Ok(o),
            }
        }
    });
    assert_failed(&e.expect_err("refused"), "frame");
}

/// `Crf` is VideoToolbox's `Quality`: a lower CRF is a bigger, better stream. The curve is
/// printed: VideoToolbox's sizes flatten towards CRF 63 (Quality near 0), so only the ends are
/// compared; the 540p proxy's `Crf(38)` stays above the proxy floor (PSNR ≥ 32 dB, SSIM ≥ 0.90).
#[test]
fn crf_orders_size_and_quality() {
    let size = Size::new(960, 540);
    let mut at = Vec::new();
    for q in [10, 20, 30, 38, 40, 45, 55, 63] {
        let c = cfg(
            VideoCodec::H264,
            size,
            gop(15),
            RateControl::Crf(q),
            EncodePurpose::Proxy,
        );
        let Some((bytes, p, ss, _)) = measure(&c, 30) else {
            return;
        };
        eprintln!("H.264 960×540 Crf({q}): {bytes} bytes, worst PSNR {p:.2} dB, SSIM {ss:.4}");
        at.push((q, bytes, p, ss));
    }
    let get = |q| *at.iter().find(|e| e.0 == q).unwrap();
    let (lo, mid, hi) = (get(10), get(20), get(40));
    assert!(
        lo.1 > hi.1 && mid.1 > hi.1,
        "CRF 10/20 bigger than 40: {at:?}"
    );
    assert!(lo.2 > hi.2, "CRF 10 better than 40: {at:?}");
    let proxy = get(38);
    assert!(
        proxy.2 >= 32.0 && proxy.3 >= 0.90,
        "the proxy floor: {proxy:?}"
    );
}

/// `Cqp(q)` bounds every frame's QP to `q`: a lower QP is a bigger, better stream, every frame
/// back with its id.
#[test]
fn cqp_bounds_the_quantiser() {
    let size = Size::new(640, 360);
    let mut at = Vec::new();
    for q in [18, 30, 42] {
        let c = cfg(
            VideoCodec::H264,
            size,
            gop(15),
            RateControl::Cqp(q),
            EncodePurpose::Proxy,
        );
        let Some((bytes, p, _, _)) = measure(&c, 30) else {
            return;
        };
        eprintln!("H.264 640×360 Cqp({q}): {bytes} bytes, worst PSNR {p:.2} dB");
        at.push((bytes, p));
    }
    assert!(
        at.windows(2).all(|w| w[0].0 > w[1].0 && w[0].1 > w[1].1),
        "QP 18 > 30 > 42 in size and PSNR: {at:?}"
    );
}

/// Colour tags reach the VUI where H.264 has a code for them, sRGB's transfer included: with no
/// `colr` box, VideoToolbox's decoder reads them back from the stream.
#[test]
fn srgb_transfer_is_tagged() {
    let size = Size::new(320, 180);
    let c = EncoderConfig {
        colour: ColourTags {
            transfer: Transfer::Srgb,
            ..ColourTags::BT709
        },
        ..cfg(
            VideoCodec::H264,
            size,
            gop(15),
            RateControl::Crf(30),
            EncodePurpose::Proxy,
        )
    };
    let Some(mut s) = open(&c) else { return };
    let (packets, _) = encode(&mut s, &nv12_frames(size, 3));
    let file = mux_tagged(s.config().unwrap(), size, &packets, ColourTags::default());
    let mut r = reader(file);
    let f = r.frame(2).unwrap();
    assert_eq!(read_id_y(&f.planes[0].data, 320, 180), Some(2));
    assert_eq!(
        (f.colour.primaries, f.colour.transfer, f.colour.matrix),
        (Primaries::Bt709, Transfer::Srgb, Matrix::Bt709)
    );
}

/// `ENCODER_HUNG` with VideoToolbox as the next candidate: an OS-class hardware encoder that
/// stops after 3 frames is abandoned and the encode restarts on VideoToolbox, every frame out.
#[test]
fn hung_encoder_falls_back_to_videotoolbox() {
    let size = Size::new(320, 180);
    let c = cfg(
        VideoCodec::H264,
        size,
        gop(15),
        RateControl::Crf(30),
        EncodePurpose::Proxy,
    );
    if open(&c).is_none() {
        return;
    }
    let hanging = FakeEncoderBackend::new("mf-ms", true, &[VideoCodec::H264])
        .behaving(EncodeBehaviour::HangAfter(3))
        .arc();
    let p = ProbeResult::new(vec![], vec![hanging, Arc::new(VideoToolboxEncoderBackend)]);
    let mut s = open_encoder(&c, &p)
        .unwrap()
        // Past VideoToolbox's first open in a process (~440 ms) on a loaded machine.
        .with_hang_deadline(Duration::from_secs(2));
    assert_eq!(s.entry().name, "mf-ms");
    let (packets, _) = encode(&mut s, &nv12_frames(size, 30));
    assert_eq!(s.entry().name, "videotoolbox");
    let notes = s.fell_back();
    assert_eq!(notes.len(), 1);
    assert_eq!(
        (notes[0].from, notes[0].to, notes[0].reason),
        ("mf-ms", "videotoolbox", FallbackReason::Hung)
    );
    let mut r = reader(mux(s.config().unwrap(), size, &packets));
    for i in 0..30 {
        assert_eq!(
            read_id_y(&r.frame(i).unwrap().planes[0].data, 320, 180),
            Some(i as u32)
        );
    }
}

/// `make_fixture --codec h264` (and `pattern_clip`) go through `TestFixture` with VideoToolbox:
/// B-frames on request, every frame back in presentation order.
#[test]
fn h264_fixture_with_b_frames() {
    let spec = ClipSpec {
        codec: VideoCodec::H264,
        b_frames: true,
        frames: 30,
        keyint: 10,
        ..ClipSpec::default()
    };
    let file = match pattern_clip(&spec) {
        Ok(f) => f,
        Err(e) if e.code == "CODEC_UNAVAILABLE" => return skip("no VideoToolbox H.264 encoder"),
        Err(e) => panic!("{e:?}"),
    };
    let d = Demuxer::open(Cursor::new(file.clone()), &Limits::default()).unwrap();
    let t = d.video().unwrap();
    let cts: Vec<i64> = (0..t.sample_count())
        .map(|n| t.sample(n).unwrap().cts)
        .collect();
    assert!(cts.windows(2).any(|w| w[1] < w[0]), "reordered");
    let mut r = reader(file);
    for i in 0..30 {
        assert_eq!(
            read_id_y(&r.frame(i).unwrap().planes[0].data, 320, 180),
            Some(i as u32)
        );
    }
}

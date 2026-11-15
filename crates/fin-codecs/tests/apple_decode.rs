//! VideoToolbox decode (plan 6B-1 Task 4, spec §13.2–13.5): frame ids and seeks on H.264, HEVC
//! Main/Main10 and AV1; AV1 bit-exact with dav1d (T3); HDR tone-mapped by the OS and tagged;
//! typed errors on corrupt input; cancel between packets; a lost session rebuilt once; Dolby
//! Vision profile 5 refused. H.264 and HEVC fixtures come from this machine's VideoToolbox
//! encoder (`fixture::pattern_clip` through `open_encoder` and `EncodePurpose::TestFixture`,
//! Task 5), AV1 from SVT-AV1; VP9 and ProRes (no encoder of ours makes them) from
//! `FIN_MEDIA_FIXTURES`. An OS feature this machine lacks skips with a notice;
//! `FIN_REQUIRE_PLATFORM_CODECS=1` makes that a failure.

#![cfg(target_os = "macos")]

use std::io::Cursor;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use fin_codecs::apple::{VideoToolboxBackend, av1_decode_available};
use fin_codecs::fixture::{ClipSpec, pattern_clip};
use fin_codecs::{
    DecodedFrame, DecoderBackend, DecoderConfig, FrameReader, ProbeResult, open_decoder,
};
use fin_container::{CodecConfig, Demuxer, Limits, VideoTrack};
use fin_core::CoreError;
use fin_media::jobs::{Profile, ToneMapped};
use fin_media::testing::read_id_y;
use fin_media::{
    ColourTags, ContentLight, DolbyVision, HdrInfo, MasteringDisplay, Matrix, PixelFormat,
    Primaries, Range, Size, Transfer, VideoCodec,
};

/// A platform feature this machine lacks: a notice, or a failure on validation hosts.
fn skip(what: &str) {
    assert!(
        std::env::var("FIN_REQUIRE_PLATFORM_CODECS").as_deref() != Ok("1"),
        "FIN_REQUIRE_PLATFORM_CODECS=1 but {what}"
    );
    eprintln!("notice: {what}; skipped");
}

/// A clip of one of the codecs under test, or `None` (skipped) when this machine has none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    H264,
    /// H.264 with B-frames: decode order differs from presentation order.
    H264B,
    Hevc,
    Hevc10,
    Av1,
}

const ALL: [Kind; 5] = [Kind::H264, Kind::H264B, Kind::Hevc, Kind::Hevc10, Kind::Av1];

fn clip(
    kind: Kind,
    frames: u32,
    size: Size,
    colour: ColourTags,
    hdr: Option<HdrInfo>,
) -> Option<Vec<u8>> {
    if kind == Kind::Av1 && !av1_decode_available() {
        skip(&format!("no VideoToolbox {kind:?} on this machine"));
        return None;
    }
    let (codec, profile) = match kind {
        Kind::H264 | Kind::H264B => (VideoCodec::H264, None),
        Kind::Hevc => (VideoCodec::Hevc, None),
        Kind::Hevc10 => (VideoCodec::Hevc, Some(Profile::Main10)),
        Kind::Av1 => (VideoCodec::Av1, None),
    };
    let file = encoded(&ClipSpec {
        codec,
        profile,
        b_frames: kind == Kind::H264B,
        frames,
        size,
        keyint: 10,
        colour,
        hdr,
        ..ClipSpec::default()
    });
    if file.is_none() {
        skip(&format!("no VideoToolbox {kind:?} on this machine"));
    }
    file
}

/// A pattern clip, or `None` when this machine has no encoder for it (`CODEC_UNAVAILABLE`).
fn encoded(spec: &ClipSpec) -> Option<Vec<u8>> {
    match pattern_clip(spec) {
        Ok(f) => Some(f),
        Err(e) if e.code == "CODEC_UNAVAILABLE" => None,
        Err(e) => panic!("{e:?}"),
    }
}

fn sdr(kind: Kind, frames: u32) -> Option<Vec<u8>> {
    clip(kind, frames, Size::new(320, 180), ColourTags::BT709, None)
}

fn platform_reader(file: Vec<u8>) -> FrameReader<Cursor<Vec<u8>>> {
    FrameReader::open(
        Cursor::new(file),
        &Limits::default(),
        &ProbeResult::platform(),
    )
    .unwrap()
}

fn track(file: &[u8]) -> (Demuxer<Cursor<Vec<u8>>>, VideoTrack) {
    let d = Demuxer::open(Cursor::new(file.to_vec()), &Limits::default()).unwrap();
    let t = d.video().cloned().unwrap();
    (d, t)
}

/// The frame id in a frame's Y plane (P010 read at 8 bits).
fn id(f: &DecodedFrame) -> Option<u32> {
    let (w, h) = (f.size.width, f.size.height);
    match f.format {
        PixelFormat::P010 => {
            let y: Vec<u8> = f.planes[0].data.chunks(2).map(|s| s[1]).collect();
            read_id_y(&y, w, h)
        }
        _ => read_id_y(&f.planes[0].data, w, h),
    }
}

fn expected_format(kind: Kind) -> PixelFormat {
    if kind == Kind::Hevc10 {
        PixelFormat::P010
    } else {
        PixelFormat::Nv12
    }
}

#[test]
fn open_decoder_picks_videotoolbox_before_software() {
    let p = ProbeResult::platform();
    let names: Vec<_> = p.decoders().iter().map(|d| d.entry().name).collect();
    assert_eq!(names, ["videotoolbox", "dav1d"]);
    assert_eq!(
        VideoToolboxBackend.entry().class,
        fin_media::backend::VendorClass::Os
    );
    for kind in [Kind::H264, Kind::Hevc10, Kind::Av1] {
        let Some(file) = sdr(kind, 3) else { continue };
        let (_, t) = track(&file);
        let dec = open_decoder(&DecoderConfig::new(&t), &p).unwrap();
        assert_eq!(dec.backend().0, "videotoolbox", "{kind:?}");
    }
}

#[test]
fn frame_ids_read_back() {
    for kind in ALL {
        let Some(file) = sdr(kind, 30) else { continue };
        let mut r = platform_reader(file);
        assert_eq!(r.backend().0, "videotoolbox", "{kind:?}");
        assert_eq!(r.table().len(), 30, "{kind:?}");
        for i in 0..30 {
            let f = r.frame(i).unwrap();
            assert_eq!(
                (f.format, f.size),
                (expected_format(kind), Size::new(320, 180)),
                "{kind:?}"
            );
            assert_eq!(id(f), Some(i as u32), "{kind:?} frame {i}");
            assert_eq!(f.tone_mapped, None);
            assert!(f.hw, "{kind:?} decodes on hardware here");
        }
    }
}

/// Every packet in decode order through the decoder alone: frames leave in pts order.
#[test]
fn frames_come_out_in_presentation_order() {
    for kind in ALL {
        let Some(file) = sdr(kind, 30) else { continue };
        let (mut d, t) = track(&file);
        let cts: Vec<i64> = (0..t.sample_count())
            .map(|n| t.sample(n).unwrap().cts)
            .collect();
        let reordered = cts.windows(2).any(|w| w[1] < w[0]);
        assert_eq!(
            reordered,
            kind == Kind::H264B,
            "{kind:?}: B-frames only where asked"
        );
        let mut dec = open_decoder(&DecoderConfig::new(&t), &ProbeResult::platform()).unwrap();
        let (mut out, mut buf) = (Vec::new(), Vec::new());
        for n in 0..t.sample_count() {
            d.read_sample(t.track, n as u32, &mut buf).unwrap();
            dec.send(&buf, t.sample(n).unwrap().cts).unwrap();
            while let Some(f) = dec.receive().unwrap() {
                out.push((f.pts, id(&f)));
            }
        }
        dec.finish().unwrap();
        while let Some(f) = dec.receive().unwrap() {
            out.push((f.pts, id(&f)));
        }
        let ids: Vec<_> = out.iter().map(|o| o.1).collect();
        assert_eq!(ids, (0..30).map(Some).collect::<Vec<_>>(), "{kind:?}");
        assert!(
            out.windows(2).all(|w| w[0].0 < w[1].0),
            "{kind:?}: pts in order"
        );
    }
}

#[test]
fn seek_to_any_frame() {
    let order = [29, 0, 15, 14, 7, 22, 3, 28, 10, 9, 21, 21, 1, 19, 11];
    for kind in ALL {
        let Some(file) = sdr(kind, 30) else { continue };
        let mut r = platform_reader(file);
        for i in order {
            assert_eq!(
                id(r.frame(i).unwrap()),
                Some(i as u32),
                "{kind:?} frame {i}"
            );
        }
    }
}

/// Every frame's planes equal dav1d's (T3, spec §13.2): VideoToolbox's NV12 is dav1d's I420
/// with U and V interleaved.
#[test]
fn av1_bit_exact_with_dav1d() {
    if !av1_decode_available() {
        return skip("no VideoToolbox AV1 decode on this machine (M3 or later)");
    }
    for (size, frames) in [
        (Size::new(320, 180), 30),
        (Size::new(1280, 720), 24),
        (Size::new(330, 186), 12),
    ] {
        let file = pattern_clip(&ClipSpec {
            frames,
            size,
            keyint: 10,
            ..ClipSpec::default()
        })
        .unwrap();
        let mut vt = platform_reader(file.clone());
        let mut sw = FrameReader::open(
            Cursor::new(file),
            &Limits::default(),
            &ProbeResult::software_only(),
        )
        .unwrap();
        assert_eq!((vt.backend().0, sw.backend().0), ("videotoolbox", "dav1d"));
        for i in 0..frames as usize {
            let a = vt.frame(i).unwrap().clone();
            let b = sw.frame(i).unwrap();
            assert_eq!((a.format, b.format), (PixelFormat::Nv12, PixelFormat::I420));
            let (w, h) = (size.width, size.height);
            for y in 0..h {
                assert_eq!(
                    a.planes[0].row(y, 1),
                    b.planes[0].row(y, 1),
                    "{size:?} frame {i} Y row {y}"
                );
            }
            for y in 0..h.div_ceil(2) {
                let uv = a.planes[1].row(y, 2);
                let (u, v) = (b.planes[1].row(y, 1), b.planes[2].row(y, 1));
                let mixed: Vec<u8> = u.iter().zip(v).flat_map(|(&u, &v)| [u, v]).collect();
                assert_eq!(uv, &mixed[..], "{size:?} frame {i} UV row {y} ({w}×{h})");
            }
        }
    }
}

fn hdr_tags(transfer: Transfer) -> (ColourTags, Option<HdrInfo>) {
    let colour = ColourTags {
        primaries: Primaries::Bt2020,
        transfer,
        matrix: Matrix::Bt2020Ncl,
        range: Range::Limited,
        siting: fin_media::ChromaSiting::Left,
    };
    let hdr = (transfer == Transfer::Pq).then_some(HdrInfo {
        mastering: Some(MasteringDisplay {
            primaries: [[8500, 39850], [6550, 2300], [35400, 14600]],
            white_point: [15635, 16450],
            max_luminance: 10_000_000,
            min_luminance: 50,
        }),
        content_light: Some(ContentLight {
            max_cll: 1000,
            max_fall: 400,
        }),
        dolby_vision: None,
    });
    (colour, hdr)
}

fn mean_abs_diff(a: &[u8], b: &[u8]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(&x, &y)| (x as f64 - y as f64).abs())
        .sum::<f64>()
        / a.len() as f64
}

/// HLG- and PQ-tagged fixtures (box tweaks over the same pattern, spec §13.3): the OS maps
/// them to 8-bit BT.709 SDR, so the frame is tagged BT.709 with `toneMapped: os`; its luma
/// follows each transfer's curve (HLG and PQ differ from each other and from the SDR reading
/// of the same pixels: a conversion that ignored the transfer would give one answer).
#[test]
fn hdr_is_tone_mapped_and_tagged() {
    let size = Size::new(320, 180);
    for kind in [Kind::Hevc10, Kind::Av1] {
        let Some(plain) = sdr(kind, 3) else { continue };
        let g = platform_reader(plain).frame(0).unwrap().clone();
        let luma = |f: &DecodedFrame| -> Vec<u8> {
            match f.format {
                PixelFormat::P010 => f.planes[0].data.chunks(2).map(|s| s[1]).collect(),
                _ => f.planes[0].data.clone(),
            }
        };
        let mut mapped = Vec::new();
        for transfer in [Transfer::Hlg, Transfer::Pq] {
            let (colour, hdr) = hdr_tags(transfer);
            let Some(file) = clip(kind, 3, size, colour, hdr) else {
                continue;
            };
            let mut r = platform_reader(file);
            assert_eq!(r.backend().0, "videotoolbox");
            let f = r.frame(0).unwrap().clone();
            assert_eq!(
                (f.format, f.size),
                (PixelFormat::Nv12, size),
                "{kind:?} {transfer:?}"
            );
            assert_eq!(f.colour, ColourTags::BT709, "{kind:?} {transfer:?}");
            assert_eq!(f.tone_mapped, Some(ToneMapped::Os), "{kind:?} {transfer:?}");
            let d = mean_abs_diff(&f.planes[0].data, &luma(&g));
            eprintln!("{kind:?} {transfer:?}: mean |ΔY| against the SDR reading {d:.1}");
            assert!(
                d > 8.0,
                "{kind:?} {transfer:?}: not tone-mapped (mean |ΔY| {d:.2})"
            );
            mapped.push(f.planes[0].data.clone());
        }
        let d = mean_abs_diff(&mapped[0], &mapped[1]);
        eprintln!("{kind:?}: mean |ΔY| HLG against PQ {d:.1}");
        assert!(
            d > 8.0,
            "{kind:?}: HLG and PQ mapped alike (mean |ΔY| {d:.2})"
        );
    }
}

/// Dolby Vision profile 5 (no backward-compatible base layer) is cut from v1 (spec §10.1);
/// profile 8.4 decodes its HLG base layer, tone-mapped.
#[test]
fn dv_profile_5_unavailable() {
    let dv = |profile, compatibility| HdrInfo {
        dolby_vision: Some(DolbyVision {
            profile,
            level: 6,
            rpu: true,
            enhancement_layer: false,
            base_layer: true,
            compatibility,
        }),
        ..HdrInfo::default()
    };
    let (pq, _) = hdr_tags(Transfer::Pq);
    let Some(file) = clip(Kind::Hevc10, 3, Size::new(320, 180), pq, Some(dv(5, 0))) else {
        return;
    };
    let (_, t) = track(&file);
    let e = open_decoder(&DecoderConfig::new(&t), &ProbeResult::platform())
        .err()
        .unwrap();
    assert_eq!(e.code, "CODEC_UNAVAILABLE");
    assert_eq!(e.details["reason"], "dolbyVisionProfile5");
    // Straight to VideoToolbox for AV1 too (dav1d is another backend's answer).
    if let Some(file) = clip(Kind::Av1, 3, Size::new(320, 180), pq, Some(dv(5, 0))) {
        let (_, t) = track(&file);
        let e = VideoToolboxBackend
            .open(&DecoderConfig::new(&t))
            .err()
            .unwrap();
        assert_eq!(
            (e.code.as_str(), &e.details["reason"]),
            ("CODEC_UNAVAILABLE", &"dolbyVisionProfile5".into())
        );
    }
    let untagged = ColourTags {
        transfer: Transfer::Unknown,
        ..pq
    };
    let Some(file) = clip(
        Kind::Hevc10,
        3,
        Size::new(320, 180),
        untagged,
        Some(dv(8, 4)),
    ) else {
        return;
    };
    let f = platform_reader(file).frame(0).unwrap().clone();
    assert_eq!(
        (f.colour, f.tone_mapped),
        (ColourTags::BT709, Some(ToneMapped::Os))
    );
}

fn assert_typed(e: &CoreError) {
    assert_eq!(e.code, "DECODE_FAILED", "{e:?}");
    assert_eq!(e.details["backend"], "videotoolbox");
    assert!(
        e.details["status"].is_i64(),
        "the OS status is a number: {e:?}"
    );
    assert!(!e.message.contains("Err") && e.details.get("error").is_none());
}

/// Truncated and bit-flipped samples are typed errors (or concealed frames), never panics or
/// hangs; a malformed parameter set is `MEDIA_CORRUPT`.
#[test]
fn corrupt_input_is_typed() {
    for kind in [Kind::H264, Kind::Hevc, Kind::Av1] {
        let Some(file) = sdr(kind, 12) else { continue };
        let (mut d, t) = track(&file);
        let mut buf = Vec::new();
        d.read_sample(t.track, 0, &mut buf).unwrap();
        let mut dec = open_decoder(&DecoderConfig::new(&t), &ProbeResult::platform()).unwrap();
        let flipped: Vec<u8> = buf
            .iter()
            .enumerate()
            .map(|(i, &b)| if i % 7 == 3 { !b } else { b })
            .collect();
        // Every non-empty case reaches VideoToolbox (only an empty packet is refused before it).
        let cases: Vec<(&str, Vec<u8>)> = vec![
            ("3 bytes", buf[..3].to_vec()),
            ("half", buf[..buf.len() / 2].to_vec()),
            ("bit-flipped", flipped),
            ("empty", Vec::new()),
        ];
        let mut from_vt = 0;
        for (n, (name, data)) in cases.iter().enumerate() {
            dec.flush().unwrap();
            let mut frames = 0;
            let r = dec
                .send(data, n as i64)
                .and_then(|_| dec.finish())
                .and_then(|_| {
                    while dec.receive()?.is_some() {
                        frames += 1;
                    }
                    Ok(())
                });
            eprintln!("{kind:?} {name}: {r:?}, {frames} frame(s)");
            match r {
                Err(e) => {
                    assert_typed(&e);
                    from_vt += usize::from(!data.is_empty());
                }
                // Concealed: VideoToolbox gave a picture for it.
                Ok(()) => assert!(
                    frames >= 1 && !data.is_empty(),
                    "{kind:?} {name}: neither an error nor a frame"
                ),
            }
        }
        assert!(
            from_vt >= 1,
            "{kind:?}: no truncated or bit-flipped packet was reported by VideoToolbox"
        );
        // The decoder still decodes the stream after the errors.
        dec.flush().unwrap();
        dec.send(&buf, 0).unwrap();
        dec.finish().unwrap();
        assert_eq!(
            id(&dec.receive().unwrap().expect("frame 0")),
            Some(0),
            "{kind:?}"
        );
    }
    let Some(file) = sdr(Kind::H264, 3) else {
        return;
    };
    let (_, mut t) = track(&file);
    let CodecConfig::Avc { avcc } = &t.config else {
        panic!("avcC")
    };
    // An SPS of garbage behind a valid NAL header (lengths intact), and a record cut short.
    let mut bad = avcc.clone();
    let sps = u16::from_be_bytes([bad[6], bad[7]]) as usize;
    bad[9..8 + sps].fill(0xff);
    for avcc in [bad, avcc[..7].to_vec()] {
        t.config = CodecConfig::Avc { avcc };
        let e = open_decoder(&DecoderConfig::new(&t), &ProbeResult::platform())
            .err()
            .unwrap();
        assert_eq!(
            (e.code.as_str(), &e.details["backend"]),
            ("MEDIA_CORRUPT", &"videotoolbox".into())
        );
    }
}

/// A corrupt sample read through `FrameReader` keeps VideoToolbox's status in the error's
/// details, beside the reader's `backend` and presented `frame`.
#[test]
fn reader_keeps_the_os_status() {
    let Some(file) = sdr(Kind::H264, 12) else {
        return;
    };
    let (_, t) = track(&file);
    let s = t.sample(0).unwrap();
    let (at, size) = (s.offset as usize, s.size as usize);
    let mut seen = 0;
    // The first NAL unit's length past the sample's end, then the payload zeroed.
    for zero_payload in [false, true] {
        let mut bad = file.clone();
        if zero_payload {
            bad[at + 4..at + size].fill(0);
        } else {
            bad[at..at + 4].copy_from_slice(&u32::MAX.to_be_bytes());
        }
        let mut r = platform_reader(bad);
        let e = match r.frame(0) {
            Ok(_) => continue,
            Err(e) => e,
        };
        eprintln!("reader: {e:?}");
        assert_typed(&e);
        assert_eq!(e.details["frame"], 0);
        seen += 1;
    }
    assert!(seen >= 1, "no corruption reached the reader as an error");
}

/// A job checks its cancel flag between packets: no VideoToolbox call holds it for long, and the
/// decoder tears down at once.
#[test]
fn cancel_within_2s() {
    let Some(file) = clip(
        Kind::H264,
        60,
        Size::new(1280, 720),
        ColourTags::BT709,
        None,
    ) else {
        return;
    };
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    let worker = std::thread::spawn(move || {
        let (mut d, t) = track(&file);
        let mut dec = open_decoder(&DecoderConfig::new(&t), &ProbeResult::platform()).unwrap();
        let (mut buf, mut sent) = (Vec::new(), 0u64);
        'run: loop {
            dec.flush().unwrap();
            for n in 0..t.sample_count() {
                if flag.load(Ordering::Relaxed) {
                    break 'run;
                }
                d.read_sample(t.track, n as u32, &mut buf).unwrap();
                dec.send(&buf, n as i64).unwrap();
                while dec.receive().unwrap().is_some() {}
                sent += 1;
            }
        }
        drop(dec);
        sent
    });
    std::thread::sleep(Duration::from_millis(500));
    let asked = Instant::now();
    cancel.store(true, Ordering::Relaxed);
    let sent = worker.join().unwrap();
    let took = asked.elapsed();
    eprintln!("cancel honoured in {took:?} after {sent} packets");
    assert!(sent > 0 && took < Duration::from_secs(2), "{took:?}");
}

/// A session the OS tears down (a GPU change, sleep) is rebuilt once and decoding goes on from
/// the last keyframe; a second loss is `DECODE_FAILED`.
#[test]
fn session_invalidation_rebuilds_once() {
    let Some(file) = encoded(&ClipSpec {
        codec: VideoCodec::H264,
        keyint: 10,
        ..ClipSpec::default()
    }) else {
        return skip("no VideoToolbox H.264 encoder");
    };
    let (mut d, t) = track(&file);
    let mut vt = fin_codecs::apple::testing::open(&DecoderConfig::new(&t)).unwrap();
    let mut buf = Vec::new();
    let mut ids = Vec::new();
    let mut failed = None;
    for n in 0..30 {
        if n == 13 || n == 24 {
            vt.invalidate_session();
        }
        d.read_sample(t.track, n, &mut buf).unwrap();
        let dec = vt.decoder();
        if let Err(e) = dec.send(&buf, n as i64) {
            failed = Some((n, e));
            break;
        }
        while let Some(f) = dec.receive().unwrap() {
            ids.push(id(&f).unwrap());
        }
    }
    let (at, e) = failed.expect("the second loss fails");
    assert_eq!(at, 24);
    assert_typed(&e);
    assert_eq!(e.details["status"], -12903);
    assert_eq!(
        ids,
        (0..24).collect::<Vec<_>>(),
        "every frame before the second loss, once"
    );
}

/// Real VP9 and ProRes clips (no encoder of ours makes either: VideoToolbox's ProRes encoder is
/// not a backend, so ProRes 422 and 4444 come from the fixture cache only):
/// `<FIN_MEDIA_FIXTURES>/video/vp9.webm`, `prores-422.mov`, `prores-4444.mov`, each decoded
/// to its last frame by VideoToolbox, ProRes at 10 bits (P010, spec §10.1).
#[test]
fn vp9_and_prores_from_fixture_cache() {
    let Some(dir) = std::env::var_os("FIN_MEDIA_FIXTURES") else {
        assert!(
            std::env::var("FIN_REQUIRE_MEDIA").as_deref() != Ok("1"),
            "FIN_REQUIRE_MEDIA=1 but FIN_MEDIA_FIXTURES is unset"
        );
        eprintln!("notice: FIN_MEDIA_FIXTURES unset; VP9 and ProRes fixture rows skipped");
        return;
    };
    let dir = std::path::PathBuf::from(dir).join("video");
    for name in ["vp9.webm", "prores-422.mov", "prores-4444.mov"] {
        let bytes = std::fs::read(dir.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        let mut r = platform_reader(bytes);
        assert_eq!(r.backend().0, "videotoolbox", "{name}");
        let n = r.table().len();
        for i in [0, n / 2, n - 1] {
            let f = r.frame(i).unwrap();
            assert!(
                matches!(f.format, PixelFormat::Nv12 | PixelFormat::P010),
                "{name}"
            );
            if name.starts_with("prores") {
                assert_eq!(
                    f.format,
                    PixelFormat::P010,
                    "{name}: ProRes is read at 10 bits"
                );
            }
        }
    }
}

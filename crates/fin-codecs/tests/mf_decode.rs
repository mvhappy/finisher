//! Media Foundation decode (plan 6B-1 Task 6, spec §13.2–13.5): frame ids and seeks on H.264
//! and AV1; AV1 bit-exact with dav1d (T3); the decoder's D3D11 device on the adapter asked for
//! (the compositor's); HEVC without the extensions and an N edition give guidance; typed errors
//! on corrupt input; cancel between packets; a lost device rebuilt once. H.264 fixtures (with
//! and without B-frames) come from this machine's Media Foundation encoder
//! (`fixture::pattern_clip`, Task 7), AV1 from SVT-AV1;
//! VP9 (no encoder of ours makes it) from `FIN_MEDIA_FIXTURES`. An OS feature this machine
//! lacks skips with a notice; `FIN_REQUIRE_PLATFORM_CODECS=1` makes that a failure.

#![cfg(windows)]

use std::io::Cursor;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use fin_codecs::fixture::{ClipSpec, pattern_clip};
use fin_codecs::mf::{self, MfDecoderBackend};
use fin_codecs::{
    DecodedFrame, DecoderBackend, DecoderConfig, FrameReader, ProbeResult, open_decoder,
};
use fin_container::{CodecConfig, Demuxer, Limits, VideoTrack};
use fin_core::CoreError;
use fin_media::testing::read_id_y;
use fin_media::{PixelFormat, Size, VideoCodec};

/// The hooks that hide codecs or Media Foundation are process-wide: tests that use them, and
/// tests that would see them, take this lock.
/// The process-wide hooks, one test at a time. It also keeps the hardware encoder sessions one at
/// a time (session limits, cancel and encode times): across processes (cargo-nextest) that is
/// `.config/nextest.toml`'s `win-media-foundation` group.
static HOOKS: Mutex<()> = Mutex::new(());

fn hooks() -> std::sync::MutexGuard<'static, ()> {
    HOOKS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A platform feature this machine lacks: a notice, or a failure on validation hosts.
fn skip(what: &str) {
    assert!(
        std::env::var("FIN_REQUIRE_PLATFORM_CODECS").as_deref() != Ok("1"),
        "FIN_REQUIRE_PLATFORM_CODECS=1 but {what}"
    );
    eprintln!("notice: {what}; skipped");
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    H264,
    /// H.264 with B-frames: decode order differs from presentation order.
    H264B,
    Av1,
}

const ALL: [Kind; 3] = [Kind::H264, Kind::H264B, Kind::Av1];

/// A pattern clip of `kind`, or `None` (skipped) when this machine cannot make or decode it.
fn clip(kind: Kind, frames: u32, size: Size) -> Option<Vec<u8>> {
    let codec = match kind {
        Kind::H264 | Kind::H264B => VideoCodec::H264,
        Kind::Av1 => VideoCodec::Av1,
    };
    if !mf::decodes(codec) {
        skip(&format!(
            "no Media Foundation {kind:?} decoder on this machine"
        ));
        return None;
    }
    let spec = ClipSpec {
        codec,
        b_frames: kind == Kind::H264B,
        frames,
        size,
        keyint: 10,
        ..ClipSpec::default()
    };
    match pattern_clip(&spec) {
        Ok(f) => Some(f),
        Err(e) if e.code == "CODEC_UNAVAILABLE" => {
            skip(&format!(
                "no {kind:?} encoder for the fixture on this machine"
            ));
            None
        }
        Err(e) => panic!("{e:?}"),
    }
}

fn sdr(kind: Kind, frames: u32) -> Option<Vec<u8>> {
    clip(kind, frames, Size::new(320, 180))
}

fn platform() -> ProbeResult {
    mf::platform(None)
}

fn reader(file: Vec<u8>, caps: &ProbeResult) -> FrameReader<Cursor<Vec<u8>>> {
    FrameReader::open(Cursor::new(file), &Limits::default(), caps).unwrap()
}

fn track(file: &[u8]) -> (Demuxer<Cursor<Vec<u8>>>, VideoTrack) {
    let d = Demuxer::open(Cursor::new(file.to_vec()), &Limits::default()).unwrap();
    let t = d.video().cloned().unwrap();
    (d, t)
}

fn id(f: &DecodedFrame) -> Option<u32> {
    read_id_y(&f.planes[0].data, f.size.width, f.size.height)
}

#[test]
fn open_decoder_picks_media_foundation_before_software() {
    let _h = hooks();
    let p = platform();
    let names: Vec<_> = p.decoders().iter().map(|d| d.entry().name).collect();
    assert_eq!(names, ["mf-ms", "dav1d"]);
    assert_eq!(
        MfDecoderBackend::microsoft().entry().class,
        fin_media::backend::VendorClass::Os
    );
    for kind in ALL {
        let Some(file) = sdr(kind, 3) else { continue };
        let (_, t) = track(&file);
        let dec = open_decoder(&DecoderConfig::new(&t), &p).unwrap();
        assert_eq!(dec.backend().0, "mf-ms", "{kind:?}");
    }
}

#[test]
fn frame_ids_read_back() {
    let _h = hooks();
    // DXVA needs a hardware adapter: WARP (a GPU-less VM) decodes in system memory (#228).
    let gpu = !mf::testing::adapters().is_empty();
    if !gpu {
        skip("no hardware adapter: frames decode in software");
    }
    for kind in ALL {
        let Some(file) = sdr(kind, 30) else { continue };
        let mut r = reader(file, &platform());
        assert_eq!(r.backend().0, "mf-ms", "{kind:?}");
        assert_eq!(r.table().len(), 30, "{kind:?}");
        for i in 0..30 {
            let f = r.frame(i).unwrap();
            assert_eq!(
                (f.format, f.size),
                (PixelFormat::Nv12, Size::new(320, 180)),
                "{kind:?}"
            );
            assert_eq!(id(f), Some(i as u32), "{kind:?} frame {i}");
            assert_eq!(f.tone_mapped, None);
            assert!(f.hw || !gpu, "{kind:?} decodes on the GPU here (DXVA)");
        }
    }
}

/// Every packet in decode order through the decoder alone: frames leave in pts order.
#[test]
fn frames_come_out_in_presentation_order() {
    let _h = hooks();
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
        let mut dec = open_decoder(&DecoderConfig::new(&t), &platform()).unwrap();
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
    let _h = hooks();
    let order = [29, 0, 15, 14, 7, 22, 3, 28, 10, 9, 21, 21, 1, 19, 11];
    for kind in ALL {
        let Some(file) = sdr(kind, 30) else { continue };
        let mut r = reader(file, &platform());
        for i in order {
            assert_eq!(
                id(r.frame(i).unwrap()),
                Some(i as u32),
                "{kind:?} frame {i}"
            );
        }
    }
}

/// Every frame's planes equal dav1d's (T3, spec §13.2): Media Foundation's NV12 is dav1d's I420
/// with U and V interleaved.
#[test]
fn av1_bit_exact_with_dav1d() {
    let _h = hooks();
    if !mf::decodes(VideoCodec::Av1) {
        return skip("no AV1 Video Extension on this machine");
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
        let mut a = reader(file.clone(), &platform());
        let mut b = reader(file, &ProbeResult::software_only());
        assert_eq!((a.backend().0, b.backend().0), ("mf-ms", "dav1d"));
        for i in 0..frames as usize {
            let x = a.frame(i).unwrap().clone();
            let y = b.frame(i).unwrap();
            assert_eq!((x.format, y.format), (PixelFormat::Nv12, PixelFormat::I420));
            for r in 0..size.height {
                assert_eq!(
                    x.planes[0].row(r, 1),
                    y.planes[0].row(r, 1),
                    "{size:?} frame {i} Y row {r}"
                );
            }
            for r in 0..size.height.div_ceil(2) {
                let uv = x.planes[1].row(r, 2);
                let (u, v) = (y.planes[1].row(r, 1), y.planes[2].row(r, 1));
                let mixed: Vec<u8> = u.iter().zip(v).flat_map(|(&u, &v)| [u, v]).collect();
                assert_eq!(uv, &mixed[..], "{size:?} frame {i} UV row {r}");
            }
        }
    }
}

/// The decoder's D3D11 device is on the adapter the session names, for every hardware adapter
/// this machine has (the worker names the compositor's: `fin-workers` checks that end).
#[test]
fn decoder_device_on_the_adapter_asked_for() {
    let _h = hooks();
    let Some(file) = sdr(Kind::Av1, 3) else {
        return;
    };
    let (_, t) = track(&file);
    let mut seen = 0;
    for luid in mf::testing::adapters() {
        let mut cfg = DecoderConfig::new(&t);
        cfg.adapter = mf::adapter(Some(luid));
        let Ok(mut dec) = mf::testing::open(&cfg) else {
            eprintln!("notice: adapter {luid:#x} has no AV1 decode; skipped");
            continue;
        };
        // An adapter with no video device (Microsoft's Basic Render Driver) decodes to system
        // memory; the device is never on another adapter.
        match dec.device_luid() {
            Some(l) => assert_eq!(l, luid),
            None => {
                eprintln!("notice: adapter {luid:#x} makes no video device; system memory");
                continue;
            }
        }
        let (mut d, _) = track(&file);
        let mut buf = Vec::new();
        d.read_sample(t.track, 0, &mut buf).unwrap();
        dec.decoder().send(&buf, 0).unwrap();
        dec.decoder().finish().unwrap();
        assert_eq!(
            id(&dec.decoder().receive().unwrap().expect("frame 0")),
            Some(0)
        );
        seen += 1;
    }
    if seen == 0 {
        skip("no hardware adapter decodes AV1 here");
    }
}

#[test]
fn hevc_without_extensions_has_guidance() {
    let _h = hooks();
    mf::testing::hide_decoders(VideoCodec::Hevc, true);
    let mut t = track(
        &pattern_clip(&ClipSpec {
            frames: 1,
            ..ClipSpec::default()
        })
        .unwrap(),
    )
    .1;
    t.params.codec = VideoCodec::Hevc;
    t.config = CodecConfig::Hevc { hvcc: Vec::new() };
    let e = mf::testing::open(&DecoderConfig::new(&t)).err().unwrap();
    mf::testing::hide_decoders(VideoCodec::Hevc, false);
    assert_eq!(e.code, "CODEC_UNAVAILABLE");
    assert_eq!(e.details["guidance"], "hevcExtensions");
    assert!(
        e.fix
            .as_deref()
            .unwrap_or("")
            .contains("HEVC Video Extensions"),
        "{e:?}"
    );
    // Through the registry no Media Foundation backend claims HEVC, so the error names the codec.
    let e = open_decoder(&DecoderConfig::new(&t), &platform())
        .err()
        .unwrap();
    assert_eq!(e.code, "CODEC_UNAVAILABLE");
}

/// An N edition without the Media Feature Pack (simulated: `mfplat.dll` reported missing):
/// Media Foundation decoders say so with guidance, and dav1d still decodes AV1.
#[test]
fn n_edition_falls_back_to_dav1d() {
    let _h = hooks();
    let file = pattern_clip(&ClipSpec {
        frames: 3,
        ..ClipSpec::default()
    })
    .unwrap();
    let (_, t) = track(&file);
    mf::testing::hide_media_foundation(true);
    let direct = mf::testing::open(&DecoderConfig::new(&t)).err();
    let mut r = reader(file, &platform());
    let backend = r.backend().0;
    let f0 = id(r.frame(0).unwrap());
    mf::testing::hide_media_foundation(false);
    let e = direct.expect("no Media Foundation");
    assert_eq!(
        (e.code.as_str(), &e.details["guidance"]),
        ("CODEC_UNAVAILABLE", &"mediaFeaturePack".into())
    );
    assert_eq!((backend, f0), ("dav1d", Some(0)));
}

fn assert_typed(e: &CoreError) {
    // A sample whose NAL lengths run past it, or that holds no NAL, is refused before the MFT
    // sees it (#493): `MEDIA_CORRUPT {reason: bitstream}`.
    if e.code == "MEDIA_CORRUPT" {
        assert_eq!(e.details["reason"], "bitstream", "{e:?}");
        assert_eq!(e.details["backend"], "mf-ms");
        assert!(e.details["frame"].is_u64(), "{e:?}");
        return;
    }
    assert_eq!(e.code, "DECODE_FAILED", "{e:?}");
    assert_eq!(e.details["backend"], "mf-ms");
    assert!(
        e.details["hresult"].is_i64(),
        "the HRESULT is a number: {e:?}"
    );
}

/// Truncated, bit-flipped and empty packets: each is a typed `DECODE_FAILED`, a
/// `MEDIA_CORRUPT {reason: bitstream}` (a length-prefixed sample that does not frame, #493) or a
/// concealed frame, never a panic or a hang; the decoder decodes the stream again after them; a malformed
/// `avcC` is `MEDIA_CORRUPT`.
#[test]
fn corrupt_input_is_typed() {
    let _h = hooks();
    for kind in ALL {
        let Some(file) = sdr(kind, 12) else { continue };
        let (mut d, t) = track(&file);
        let mut buf = Vec::new();
        d.read_sample(t.track, 0, &mut buf).unwrap();
        let mut dec = open_decoder(&DecoderConfig::new(&t), &platform()).unwrap();
        let flipped: Vec<u8> = buf
            .iter()
            .enumerate()
            .map(|(i, &b)| if i % 7 == 3 { !b } else { b })
            .collect();
        let cases: Vec<(&str, Vec<u8>)> = vec![
            ("3 bytes", buf[..3].to_vec()),
            ("half", buf[..buf.len() / 2].to_vec()),
            ("bit-flipped", flipped),
            ("empty", Vec::new()),
        ];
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
            if let Err(e) = r {
                assert_typed(&e);
            }
        }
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
    // A sample of zero-length NALs (the CLI fixtures' stub): refused before the MFT sees it,
    // frame 0 being the first packet since the flush (#493); the MFT would take it silently.
    let (_, t) = track(&file);
    let mut dec = open_decoder(&DecoderConfig::new(&t), &platform()).unwrap();
    dec.flush().unwrap();
    let e = dec.send(&[0u8; 64], 0).unwrap_err();
    assert_eq!(
        (e.code.as_str(), &e.details["reason"], &e.details["frame"]),
        ("MEDIA_CORRUPT", &"bitstream".into(), &0.into()),
        "{e:?}"
    );
    let (_, mut t) = track(&file);
    let CodecConfig::Avc { avcc } = &t.config else {
        panic!("avcC")
    };
    t.config = CodecConfig::Avc {
        avcc: avcc[..7].to_vec(),
    };
    let e = open_decoder(&DecoderConfig::new(&t), &platform())
        .err()
        .unwrap();
    assert_eq!(
        (e.code.as_str(), &e.details["backend"]),
        ("MEDIA_CORRUPT", &"mf-ms".into())
    );
}

#[test]
fn cancel_within_2s() {
    let _h = hooks();
    let Some(file) = clip(Kind::Av1, 60, Size::new(1280, 720)) else {
        return;
    };
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    let worker = std::thread::spawn(move || {
        let (mut d, t) = track(&file);
        let mut dec = open_decoder(&DecoderConfig::new(&t), &platform()).unwrap();
        let (mut buf, mut sent) = (Vec::new(), 0u64);
        'run: loop {
            dec.flush().unwrap();
            for n in 0..t.sample_count() {
                if flag.load(Ordering::Relaxed) {
                    break 'run;
                }
                d.read_sample(t.track, n as u32, &mut buf).unwrap();
                dec.send(&buf, t.sample(n).unwrap().cts).unwrap();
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

/// A lost device (simulated: the next packet reports `DXGI_ERROR_DEVICE_REMOVED`) is rebuilt
/// and the run replayed from its keyframe, every frame once; a second loss inside the window
/// fails typed.
#[test]
fn device_loss_rebuilds_once() {
    let _h = hooks();
    let Some(file) = sdr(Kind::Av1, 20) else {
        return;
    };
    let (mut d, t) = track(&file);
    let mut dec = mf::testing::open(&DecoderConfig::new(&t)).unwrap();
    let (mut buf, mut ids) = (Vec::new(), Vec::new());
    for n in 0..t.sample_count() {
        if n == 5 {
            dec.lose_device_next();
        }
        d.read_sample(t.track, n as u32, &mut buf).unwrap();
        dec.decoder().send(&buf, t.sample(n).unwrap().cts).unwrap();
        while let Some(f) = dec.decoder().receive().unwrap() {
            ids.push(id(&f));
        }
    }
    dec.decoder().finish().unwrap();
    while let Some(f) = dec.decoder().receive().unwrap() {
        ids.push(id(&f));
    }
    assert_eq!(ids, (0..20).map(Some).collect::<Vec<_>>());
    assert_eq!(dec.sessions_made(), 2);
    dec.lose_device_next();
    d.read_sample(t.track, 0, &mut buf).unwrap();
    let e = dec
        .decoder()
        .send(&buf, 0)
        .expect_err("a second loss inside the window");
    assert_eq!(
        (e.code.as_str(), &e.details["hresult"]),
        ("DECODE_FAILED", &(0x887A_0005_u32 as i32).into())
    );
    // Outside the window a loss is rebuilt again.
    dec.set_rebuild_window(Duration::ZERO);
    dec.decoder().flush().unwrap();
    dec.lose_device_next();
    dec.decoder().send(&buf, 0).unwrap();
    assert_eq!(dec.sessions_made(), 3);
}

/// A device lost while a keyframe goes in, with frames of the GOP before it possibly still
/// inside the MFT: every frame still comes out once, or the loss is a typed `DECODE_FAILED`
/// (never a frame silently missing).
#[test]
fn loss_at_a_keyframe_loses_no_frame() {
    let _h = hooks();
    for kind in ALL {
        let Some(file) = sdr(kind, 30) else { continue };
        let (mut d, t) = track(&file);
        let mut dec = mf::testing::open(&DecoderConfig::new(&t)).unwrap();
        let (mut buf, mut ids) = (Vec::new(), Vec::new());
        let mut failed = None;
        for n in 0..t.sample_count() {
            let s = t.sample(n).unwrap();
            if n > 0 && s.keyframe && failed.is_none() && dec.sessions_made() == 1 {
                dec.lose_device_next();
            }
            d.read_sample(t.track, n as u32, &mut buf).unwrap();
            if let Err(e) = dec.decoder().send(&buf, s.cts) {
                failed = Some(e);
                break;
            }
            while let Some(f) = dec.decoder().receive().unwrap() {
                ids.push(id(&f));
            }
        }
        match failed {
            Some(e) => assert_typed(&e),
            None => {
                dec.decoder().finish().unwrap();
                while let Some(f) = dec.decoder().receive().unwrap() {
                    ids.push(id(&f));
                }
                assert_eq!(ids, (0..30).map(Some).collect::<Vec<_>>(), "{kind:?}");
                assert_eq!(dec.sessions_made(), 2, "{kind:?}: rebuilt once");
            }
        }
    }
}

/// The per-fixture YUV hash the cross-OS T3 row compares (plan Task 21): BLAKE3 of every frame's
/// planes in order, with the fixture's own BLAKE3, appended to `FIN_T3_HASHES` when set. The
/// fixture is `FIN_MEDIA_FIXTURES/video/h264-t3.mp4` when present (one file decoded on every
/// OS), else this machine's own H.264 pattern clip.
#[test]
fn h264_yuv_hash_recorded() {
    let _h = hooks();
    let fixed = std::env::var_os("FIN_MEDIA_FIXTURES")
        .map(|d| {
            std::path::PathBuf::from(d)
                .join("video")
                .join("h264-t3.mp4")
        })
        .and_then(|p| std::fs::read(p).ok());
    let Some(file) = fixed.or_else(|| sdr(Kind::H264, 30)) else {
        return;
    };
    let mut r = reader(file.clone(), &platform());
    let mut h = blake3::Hasher::new();
    for i in 0..r.table().len() {
        let f = r.frame(i).unwrap();
        h.update(&f.planes[0].data);
        h.update(&f.planes[1].data);
    }
    let line = format!(
        "{{\"os\":\"windows\",\"backend\":\"{}\",\"fixture\":\"{}\",\"yuv\":\"{}\"}}\n",
        r.backend().0,
        blake3::hash(&file).to_hex(),
        h.finalize().to_hex()
    );
    eprint!("{line}");
    if let Some(out) = std::env::var_os("FIN_T3_HASHES") {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(out)
            .unwrap();
        f.write_all(line.as_bytes()).unwrap();
    }
}

/// VP9 from the fixture cache (no encoder of ours makes it): `video/vp9.webm`.
#[test]
fn vp9_from_fixture_cache() {
    let _h = hooks();
    let Some(dir) = std::env::var_os("FIN_MEDIA_FIXTURES") else {
        return skip("FIN_MEDIA_FIXTURES is not set (video/vp9.webm)");
    };
    let path = std::path::PathBuf::from(dir).join("video").join("vp9.webm");
    let Ok(file) = std::fs::read(&path) else {
        return skip(&format!("{} is missing", path.display()));
    };
    let mut r = reader(file, &platform());
    assert_eq!(r.backend().0, "mf-ms");
    let n = r.table().len().min(30);
    for i in 0..n {
        let f = r.frame(i).unwrap();
        assert!(matches!(f.format, PixelFormat::Nv12 | PixelFormat::P010));
    }
}

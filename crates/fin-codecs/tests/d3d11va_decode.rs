//! D3D11VA decoding of VP9 and AV1 (6B-2 Task 12): the `StatelessBackend` and the `d3d11va`
//! decoder over the scripted device fake on every OS (the buffers submitted are the DXVA
//! filling's, every begun frame ended, `E_PENDING` retried, a stall or a lost device typed and
//! handled by the session as a hang), then the Windows GPU bench's T3 rows (`hardware`,
//! `FIN_REQUIRE_D3D11VA=1`; `FIN_BLESS_DXVA=1` re-blesses the golden dumps from them).

use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use cros_codecs::codec::vp9::parser::Header as Vp9Header;
use fin_codecs::av1::Dav1dBackend;
use fin_codecs::d3d11va::dxva::BufferKind;
use fin_codecs::d3d11va::{
    D3d11va, D3d11vaBackend, D3d11vaDecoderBackend, DXVA_NO_ENCRYPT, DecoderConfigDesc,
    DxvaProfile, choose, download_deadline, open_local,
};
use fin_codecs::fixture::{ClipSpec, SvtKnobs, av1_packets, pattern_clip};
use fin_codecs::stateless::vp9::{Vp9Machine, Vp9Options};
use fin_codecs::stateless::{
    CodecPicture, Limits, PictureDesc, REF_SLOTS, StatelessBackend, StatelessDecoder,
    SurfaceFormat, SurfaceId,
};
use fin_codecs::testing::d3d11va_fake::{FakeAdapter, FakeHost, Query};
use fin_codecs::testing::dxva::{av1_pictures, vp9_pictures};
use fin_codecs::{
    DeadlineRule, DecodedFrame, DecoderBackend, DecoderConfig, FrameReader, LocalDecoder,
    ProbeResult, StreamDesc, is_device_removed, is_gpu_hang,
};
use fin_container::{Demuxer, Limits as DemuxLimits, VideoTrack};
use fin_core::CoreError;
use fin_media::backend::VendorClass;
use fin_media::{Chroma, VideoCodec};

const DGPU: u64 = 0x0000_0001_0000_7550;
const SECOND: Duration = Duration::from_secs(1);

fn gpu() -> FakeAdapter {
    FakeAdapter::gpu(DGPU, 0x1002, 0x7550)
        .listing(DxvaProfile::Vp9Profile0.guid(), &[SurfaceFormat::Nv12])
        .listing(
            DxvaProfile::Vp9Profile2.guid(),
            &[SurfaceFormat::Nv12, SurfaceFormat::P010],
        )
        .listing(
            DxvaProfile::Av1Profile0.guid(),
            &[SurfaceFormat::Nv12, SurfaceFormat::P010],
        )
}

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/vp9")
}

/// A vector's track and packets.
fn vector(name: &str) -> (VideoTrack, Vec<Vec<u8>>) {
    let file = std::fs::read(dir().join(format!("{name}.webm"))).unwrap();
    let mut demux = Demuxer::open(Cursor::new(file), &DemuxLimits::default()).unwrap();
    let track = demux.video().cloned().unwrap();
    let packets = (0..track.sample_count())
        .map(|i| {
            let mut buf = Vec::new();
            demux.read_sample(track.track, i as u32, &mut buf).unwrap();
            buf
        })
        .collect();
    (track, packets)
}

/// Each shown frame's size in a vector's `.md5` (`<md5>  <name>-<w>x<h>-<n>.i420`).
fn md5_lines(name: &str) -> Vec<(String, (u32, u32))> {
    let text = std::fs::read_to_string(dir().join(format!("{name}.webm.md5"))).unwrap();
    text.lines()
        .map(|l| {
            let (md5, file) = l.split_once("  ").unwrap();
            let mut parts = file.rsplit('-');
            parts.next();
            let (w, h) = parts.next().unwrap().split_once('x').unwrap();
            (md5.to_string(), (w.parse().unwrap(), h.parse().unwrap()))
        })
        .collect()
}

/// Sends every packet, collecting frames; the first error ends it.
fn run(d: &mut dyn LocalDecoder, packets: &[Vec<u8>]) -> Result<Vec<DecodedFrame>, CoreError> {
    let mut out = Vec::new();
    for (pts, p) in packets.iter().enumerate() {
        d.send(p, pts as i64)?;
        while let Some(f) = d.receive()? {
            out.push(f);
        }
    }
    d.finish()?;
    while let Some(f) = d.receive()? {
        out.push(f);
    }
    Ok(out)
}

fn vp9_decoder(host: &FakeHost, deadline: Duration) -> Box<dyn LocalDecoder> {
    let c = choose(host, Some(DGPU), None, VideoCodec::Vp9, 8)
        .unwrap()
        .unwrap();
    let backend = D3d11vaBackend::new(D3d11va::new(c, VideoCodec::Vp9), deadline);
    let make = || Vp9Machine::new(Vp9Options { ref_scaling: true });
    Box::new(StatelessDecoder::new(
        make,
        backend,
        Limits::default(),
        deadline,
    ))
}

fn av1_units(frames: u32) -> Vec<Vec<u8>> {
    let spec = ClipSpec {
        frames,
        ..ClipSpec::default()
    };
    (av1_packets(&spec, SvtKnobs::default()).unwrap().into_iter())
        .map(|p| p.data)
        .collect()
}

fn count(host: &FakeHost, f: impl Fn(&Query) -> bool) -> usize {
    host.log().iter().filter(|q| f(q)).count()
}

/// The buffers each assembled picture would submit.
fn assembled(pictures: &[fin_codecs::d3d11va::dxva::Assembled]) -> Vec<Vec<(BufferKind, Vec<u8>)>> {
    pictures.iter().map(|a| a.buffers().to_vec()).collect()
}

#[test]
fn backend_submits_the_dxva_buffers() {
    // VP9: every picture's three buffers, in order, are the filling's bytes; every begun frame
    // is ended; each shown frame downloads at its own size (a smaller frame in a larger
    // surface: the resize vectors).
    for name in [
        "vp90-2-10-show-existing-frame",
        "vp90-2-21-resize_inter_320x180_7_3-4",
        "vp92-2-20-10bit-yuv420",
    ] {
        let host = FakeHost::new(vec![gpu()]);
        let depth = if name.starts_with("vp92") { 10 } else { 8 };
        let c = choose(&host, Some(DGPU), None, VideoCodec::Vp9, depth)
            .unwrap()
            .unwrap();
        let backend = D3d11vaBackend::new(D3d11va::new(c, VideoCodec::Vp9), SECOND);
        let make = || Vp9Machine::new(Vp9Options { ref_scaling: true });
        let mut d = StatelessDecoder::new(make, backend, Limits::default(), SECOND);
        let (_, packets) = vector(name);
        let frames = run(&mut d, &packets).unwrap();
        let sizes: Vec<_> = frames
            .iter()
            .map(|f| (f.size.width, f.size.height))
            .collect();
        let want: Vec<_> = md5_lines(name).into_iter().map(|(_, s)| s).collect();
        assert_eq!(sizes, want, "{name}");
        let submitted = host.submissions();
        assert_eq!(
            submitted,
            assembled(&vp9_pictures(&packets).unwrap()),
            "{name}"
        );
        for s in &submitted {
            let kinds: Vec<_> = s.iter().map(|(k, _)| *k).collect();
            assert_eq!(
                kinds,
                [
                    BufferKind::PictureParameters,
                    BufferKind::SliceControl,
                    BufferKind::Bitstream
                ]
            );
        }
        let begun = count(&host, |q| matches!(q, Query::BeginFrame(..)));
        let ended = count(&host, |q| matches!(q, Query::EndFrame(..)));
        assert_eq!((begun, ended), (submitted.len(), submitted.len()), "{name}");
        assert_eq!(d.backend_ref().pictures() as usize, submitted.len());
    }
    // AV1: the same over an SVT-AV1 clip.
    let host = FakeHost::new(vec![gpu()]);
    let c = choose(&host, Some(DGPU), None, VideoCodec::Av1, 8)
        .unwrap()
        .unwrap();
    let backend = D3d11vaBackend::new(D3d11va::new(c, VideoCodec::Av1), SECOND);
    let make = fin_codecs::stateless::av1::Av1Machine::new;
    let mut d = StatelessDecoder::new(make, backend, Limits::default(), SECOND);
    let units = av1_units(12);
    assert_eq!(run(&mut d, &units).unwrap().len(), 12);
    assert_eq!(
        host.submissions(),
        assembled(&av1_pictures(&units).unwrap())
    );
}

#[test]
fn decoder_made_for_the_array_with_the_clear_config() {
    // The first usable config (raw, no encryption) at the array's picture size; VP9 arrays
    // aligned to 16, AV1 to 128 (the sequence's largest frame).
    let encrypted = DecoderConfigDesc {
        index: 0,
        bitstream_raw: 1,
        encryption: fin_codecs::d3d11va::Guid(7),
        min_surfaces: 0,
    };
    let clear = DecoderConfigDesc {
        index: 1,
        bitstream_raw: 1,
        encryption: DXVA_NO_ENCRYPT,
        min_surfaces: 0,
    };
    let host = FakeHost::new(vec![gpu().configs(vec![encrypted, clear])]);
    let mut d = vp9_decoder(&host, SECOND);
    let (_, packets) = vector("vp90-2-02-size-66x66");
    run(&mut *d, &packets).unwrap();
    let made: Vec<_> = (host.log().into_iter())
        .filter_map(|q| match q {
            Query::CreateDecoder(_, plan, index) => Some((plan, index)),
            _ => None,
        })
        .collect();
    assert_eq!(made.len(), 1, "one decoder for the stream");
    let (plan, index) = made[0];
    assert_eq!(index, 1);
    assert_eq!((plan.visible, plan.width, plan.height), ((66, 66), 80, 80));
}

#[test]
fn pending_begin_is_retried_then_a_stall() {
    // `E_PENDING` three times per picture: retried, every picture decodes.
    let host = FakeHost::new(vec![gpu().pending_begins(3)]);
    let mut d = vp9_decoder(&host, SECOND);
    let (_, packets) = vector("vp90-2-02-size-08x08");
    let frames = run(&mut *d, &packets).unwrap();
    assert_eq!(frames.len(), md5_lines("vp90-2-02-size-08x08").len());
    let pictures = host.submissions().len();
    assert_eq!(
        count(&host, |q| matches!(q, Query::BeginFrame(..))),
        4 * pictures
    );
    // For good: `GPU_UNAVAILABLE {reason: stalled}` at the backend's deadline, a session hang.
    let host = FakeHost::new(vec![gpu().pending_begins(u32::MAX)]);
    let deadline = Duration::from_millis(80);
    let mut d = vp9_decoder(&host, deadline);
    let t = Instant::now();
    let e = d.send(&packets[0], 0).unwrap_err();
    assert!(t.elapsed() >= deadline, "{:?}", t.elapsed());
    assert_eq!(e.details["reason"], "stalled", "{e:?}");
    assert!(is_gpu_hang(&e) && !is_device_removed(&e));
    assert!(e.details["stalledMs"].as_u64().unwrap() >= 80);
    assert_eq!(
        count(&host, |q| matches!(q, Query::EndFrame(..))),
        0,
        "never begun"
    );
}

#[test]
fn failed_submission_still_ends_the_frame() {
    // A decoder buffer too small for the picture: `DECODE_FAILED`, and `DecoderEndFrame`.
    let host = FakeHost::new(vec![gpu().buffer_size(64)]);
    let mut d = vp9_decoder(&host, SECOND);
    let (_, packets) = vector("vp90-2-02-size-130x132");
    let e = d.send(&packets[0], 0).unwrap_err();
    assert_eq!(e.code, "DECODE_FAILED", "{e:?}");
    assert_eq!(count(&host, |q| matches!(q, Query::BeginFrame(..))), 1);
    assert_eq!(count(&host, |q| matches!(q, Query::EndFrame(..))), 1);
    // A device lost at submission is typed as removed (a session hang).
    let host = FakeHost::new(vec![gpu().removed_on_submit()]);
    let mut d = vp9_decoder(&host, SECOND);
    let e = d.send(&packets[0], 0).unwrap_err();
    assert!(is_device_removed(&e), "{e:?}");
    assert_eq!(count(&host, |q| matches!(q, Query::EndFrame(..))), 1);
}

fn stream(codec: VideoCodec, bit_depth: u8) -> StreamDesc {
    StreamDesc {
        codec,
        profile: None,
        bit_depth,
        chroma: Chroma::Yuv420,
    }
}

#[test]
fn decoder_backend_is_d3d11va_on_the_gpu() {
    let host = FakeHost::new(vec![gpu()]);
    let caps = choose(&host, Some(DGPU), None, VideoCodec::Vp9, 8)
        .unwrap()
        .unwrap()
        .caps;
    assert!(caps.vp9_ref_scaling, "every DXVA VP9 row scales references");
    let b = D3d11vaDecoderBackend::new(FakeHost::new(vec![gpu()]), caps);
    assert_eq!(b.entry().name, "d3d11va");
    assert_eq!(b.entry().class, VendorClass::Gpu);
    assert!(b.hw());
    assert_eq!(
        b.adapter(),
        None,
        "no registry adapter while the copy path is the CPU"
    );
    for (codec, depth) in [
        (VideoCodec::Vp9, 8),
        (VideoCodec::Vp9, 10),
        (VideoCodec::Av1, 8),
        (VideoCodec::Av1, 10),
    ] {
        assert!(b.decodes(&stream(codec, depth)), "{codec:?} {depth}");
    }
    assert!(!b.decodes(&stream(VideoCodec::H264, 8)));
    assert!(!b.decodes(&stream(VideoCodec::Vp9, 12)));
    // An adapter with AV1 only: no VP9 row, no reference scaling.
    let av1_only = FakeAdapter::gpu(DGPU, 0x1002, 0x7550)
        .listing(DxvaProfile::Av1Profile0.guid(), &[SurfaceFormat::Nv12]);
    let host = FakeHost::new(vec![av1_only]);
    let caps = choose(&host, Some(DGPU), None, VideoCodec::Av1, 8)
        .unwrap()
        .unwrap()
        .caps;
    assert!(!caps.vp9_ref_scaling);
    // Outside a session it does not open (Decision 3a).
    let (track, _) = vector("vp90-2-02-size-08x08");
    let e = b.open(&DecoderConfig::new(&track)).err().unwrap();
    assert_eq!(e.code, "CODEC_UNAVAILABLE");
    assert_eq!(e.details["reason"], "session");
}

#[test]
fn open_local_decodes_with_reference_scaling_and_the_download_deadline() {
    // VP9 through `open_local`: the device's reference scaling decodes the resize vector.
    let name = "vp90-2-21-resize_inter_320x180_5_1-2";
    let (track, packets) = vector(name);
    let host = FakeHost::new(vec![gpu()]);
    let mut d = open_local(&host, &DecoderConfig::new(&track)).unwrap();
    assert_eq!(d.backend().0, "d3d11va");
    assert_eq!(d.device_luid(), Some(DGPU));
    assert_eq!(run(&mut *d, &packets).unwrap().len(), md5_lines(name).len());
    // A GPU that never finishes a copy: the backend waits `download_deadline(session)` (the
    // session's is `max(2 s, 120 frames)`), then answers `stalled`.
    let clip = pattern_clip(&ClipSpec {
        frames: 2,
        ..ClipSpec::default()
    })
    .unwrap();
    let demux = Demuxer::open(Cursor::new(clip), &DemuxLimits::default()).unwrap();
    let track = demux.video().cloned().unwrap();
    let session = DeadlineRule::DECODE.of(&track.table);
    let host = FakeHost::new(vec![gpu().copy_never_done()]);
    let mut d = open_local(&host, &DecoderConfig::new(&track)).unwrap();
    let t = Instant::now();
    let e = run(&mut *d, &av1_units(2)).unwrap_err();
    let took = t.elapsed();
    assert!(is_gpu_hang(&e), "{e:?}");
    assert!(
        took >= download_deadline(session) && took < session,
        "{took:?}"
    );
    // Not AV1 or VP9: not here.
    let host = FakeHost::new(vec![FakeAdapter::warp(DGPU)]);
    let e = open_local(&host, &DecoderConfig::new(&track))
        .err()
        .unwrap();
    assert_eq!(e.code, "CODEC_UNAVAILABLE");
}

#[test]
fn stall_falls_back_to_the_next_decoder() {
    // Through the registry: `d3d11va` opens in a session with dav1d after it; a copy the GPU
    // never finishes is a stall, the session replays into dav1d, every frame comes once.
    falls_back_to_dav1d(FakeHost::new(vec![gpu().copy_never_done()]));
}

#[test]
fn device_lost_at_the_frame_end_wins_over_a_failed_submission() {
    // The buffers do not fit (`DECODE_FAILED`) and `DecoderEndFrame` then loses the device:
    // the answer is the lost device, so the session still falls back and replays.
    let host = FakeHost::new(vec![gpu().buffer_size(64).removed_on_end()]);
    let mut d = vp9_decoder(&host, SECOND);
    let (_, packets) = vector("vp90-2-02-size-130x132");
    let e = d.send(&packets[0], 0).unwrap_err();
    assert!(is_device_removed(&e) && is_gpu_hang(&e), "{e:?}");
    assert_eq!(count(&host, |q| matches!(q, Query::EndFrame(..))), 1);
    falls_back_to_dav1d(FakeHost::new(vec![gpu().buffer_size(64).removed_on_end()]));
}

#[test]
fn vp9_header_lengths_past_the_frame_refused_before_begin() {
    // A frame whose uncompressed and compressed header lengths add up past its own bytes is
    // refused before `DecoderBeginFrame`: the driver never sees the lengths.
    let host = FakeHost::new(vec![gpu()]);
    let c = choose(&host, Some(DGPU), None, VideoCodec::Vp9, 8)
        .unwrap()
        .unwrap();
    let mut b = D3d11vaBackend::new(D3d11va::new(c, VideoCodec::Vp9), SECOND);
    b.alloc_surfaces(SurfaceFormat::Nv12, (64, 64), 10).unwrap();
    let header = Vp9Header {
        width: 64,
        height: 64,
        uncompressed_header_size_in_bytes: 20,
        header_size_in_bytes: 40,
        ..Vp9Header::default()
    };
    let frame = [0u8; 59];
    let pic = PictureDesc {
        target: SurfaceId(0),
        coded: (64, 64),
        bit_depth: 8,
        codec: CodecPicture::Vp9 {
            header: &header,
            frame: &frame,
            refs: [None; REF_SLOTS],
            ref_sizes: [(0, 0); REF_SLOTS],
            use_prev_frame_mvs: false,
        },
    };
    let e = b.begin_picture(&pic).unwrap_err();
    assert_eq!(e.code, "DECODE_FAILED", "{e:?}");
    assert_eq!(e.details["reason"], "headerSize", "{e:?}");
    assert_eq!(count(&host, |q| matches!(q, Query::BeginFrame(..))), 0);
}

/// Opens an AV1 clip through the registry with `host`'s `d3d11va` before dav1d: `d3d11va`
/// hangs, the session replays into dav1d, every frame comes once.
fn falls_back_to_dav1d(host: FakeHost) {
    let clip = pattern_clip(&ClipSpec {
        frames: 8,
        keyint: 4,
        ..ClipSpec::default()
    })
    .unwrap();
    let caps = choose(&host, Some(DGPU), None, VideoCodec::Av1, 8)
        .unwrap()
        .unwrap()
        .caps;
    let probe = ProbeResult::new(
        vec![
            Arc::new(D3d11vaDecoderBackend::new(host, caps)),
            Arc::new(Dav1dBackend),
        ],
        vec![],
    );
    let mut r = FrameReader::open(Cursor::new(clip), &DemuxLimits::default(), &probe).unwrap();
    for i in 0..8 {
        let f = r.frame(i).unwrap();
        assert_eq!(
            fin_media::testing::read_id_y(&f.planes[0].data, 320, 180),
            Some(i as u32)
        );
    }
    assert_eq!(r.backend().0, "dav1d");
    assert!(probe.decoder_hangs().hung("d3d11va"));
}

/// The Windows GPU bench rows (plan Task 12, hardware half): unverified until the bench runs
/// them with `FIN_REQUIRE_D3D11VA=1`.
#[cfg(windows)]
#[path = "d3d11va_decode/hardware.rs"]
mod hardware;

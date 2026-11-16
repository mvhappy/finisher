//! 6F Task 6: the proxy demuxed from byte ranges (Decision 9) and the one sampling rule
//! (Decision 11). Fixtures are generated here: SVT-AV1 pattern clips and libopus tones through
//! `fin-codecs` (a native-only dev-dependency), muxed by `fin-container` as the proxy recipe v2
//! muxes them (`moov` first, Opus with its edit list).
#![cfg(all(feature = "main", not(target_arch = "wasm32")))]

use std::io::{Cursor, Read, Seek, SeekFrom};

use fin_codecs::fixture::{ClipSpec, pattern_clip};
use fin_codecs::{
    AudioEncoderConfig, DecoderConfig, ProbeResult, open_audio_encoder, open_decoder,
};
use fin_container::{
    AudioTrackConfig, CodecConfig, Demuxer, Limits, Mp4Options, Mp4Writer, VideoTrackConfig,
};
use fin_core::Rational;
use fin_media::backend::EncodePurpose;
use fin_media::table_bin;
use fin_media::testing::read_id_y;
use fin_media::{AudioCodec, ColourTags, Rotation, SampleTable, Size, frame_at};
use fin_wasm::core::demux::{
    self, FIRST_FETCH, MAX_HELD, NeedBytes, ProxyIndex, SparseFile, Step, chunk, open_proxy,
};
use fin_wasm::core::frames::{SourceTable, source_frame};

const PIECE: u64 = 64 << 10;

/// A pattern clip as SVT-AV1 encodes it (`moov` first: `Mp4Options::default`'s reserve).
fn av1_clip(frames: u32, keyint: u32, vfr: bool, rotation: Rotation) -> Vec<u8> {
    pattern_clip(&ClipSpec {
        frames,
        keyint,
        vfr,
        rotation,
        size: Size::new(192, 108),
        ..ClipSpec::default()
    })
    .expect("SVT-AV1 encodes the pattern")
}

/// Answers `Need`s in 64 KiB pieces (aligned) until `step` is ready; returns the pieces served.
fn serve<T>(
    bytes: &[u8],
    file: &mut SparseFile,
    mut step: impl FnMut(&mut SparseFile) -> Step<T>,
) -> (T, usize) {
    let mut pieces = 0;
    loop {
        match step(file) {
            Step::Ready(t) => return (t, pieces),
            Step::Need(NeedBytes { from, to }) => {
                assert!(from < to && to <= bytes.len() as u64, "{from}..{to}");
                let at = from / PIECE * PIECE;
                let end = (at + PIECE).min(bytes.len() as u64);
                file.insert(at, &bytes[at as usize..end as usize]).unwrap();
                pieces += 1;
                assert!(pieces < 10_000, "Need never settles");
            }
        }
    }
}

fn whole(bytes: &[u8]) -> SparseFile {
    let mut f = SparseFile::new(bytes.len() as u64);
    f.insert(0, bytes).unwrap();
    f
}

fn ready<T>(s: Step<T>) -> T {
    match s {
        Step::Ready(t) => t,
        Step::Need(n) => panic!("needs {n:?} of a whole file"),
    }
}

fn index_of(bytes: &[u8]) -> ProxyIndex {
    ready(open_proxy(&mut whole(bytes)).unwrap())
}

#[test]
fn need_bytes_then_ready() {
    let bytes = av1_clip(48, 12, false, Rotation::R0);
    let mut file = SparseFile::new(bytes.len() as u64);
    // Nothing held: the first ask is the first 256 KiB (proxies are `moov` first).
    match open_proxy(&mut file).unwrap() {
        Step::Need(n) => assert_eq!(
            n,
            NeedBytes {
                from: 0,
                to: FIRST_FETCH.min(bytes.len() as u64)
            }
        ),
        Step::Ready(_) => panic!("ready with no bytes"),
    }
    let (idx, pieces) = serve(&bytes, &mut file, |f| open_proxy(f).unwrap());
    assert!(pieces >= 1);
    assert_eq!(idx, index_of(&bytes), "the same index as the whole file");
    assert_eq!(idx.video.samples, 48);
    assert!(
        idx.video.codec.starts_with("av01.0."),
        "{}",
        idx.video.codec
    );
    assert!(idx.audio.is_none());
    // The moov came in without the media: the samples' bytes are still asked for.
    let last = idx.video_samples().last().copied().unwrap();
    if !file.covers(last.offset, last.offset + last.size as u64) {
        assert!(matches!(chunk(&mut file, &idx, 47).unwrap(), Step::Need(_)));
    }
}

#[test]
fn codec_string_av1_and_h264() {
    // av1C: marker/version 0x81; seq_profile 0, seq_level_idx 8 (4.0); tier 0, 8-bit, 4:2:0
    // with colocated siting; no config OBUs.
    let av1c = vec![0x81, 0x08, 0x0c, 0x00];
    // avcC: version 1, High (100), constraints 0, level 4.0 (40), lengthSize 4, one SPS/PPS.
    let avcc = vec![
        1, 100, 0, 40, 0xff, 0xe1, 0, 4, 0x67, 0x64, 0x00, 0x28, 1, 0, 2, 0x68, 0xce,
    ];
    // Main 10 (seq_profile 0, high_bitdepth), level 5.1 (13), high tier.
    let av1c_10 = vec![0x81, 0x0d, 0xcc, 0x00];
    for (config, codec) in [
        (CodecConfig::Av1 { av1c: av1c.clone() }, "av01.0.08M.08"),
        (
            CodecConfig::Av1 {
                av1c: av1c_10.clone(),
            },
            "av01.0.13H.10",
        ),
        (CodecConfig::Avc { avcc: avcc.clone() }, "avc1.640028"),
    ] {
        let payload = match &config {
            CodecConfig::Av1 { av1c } => av1c.clone(),
            CodecConfig::Avc { avcc } => avcc.clone(),
            _ => unreachable!(),
        };
        let bytes = synthetic(config, 8, 4);
        let idx = index_of(&bytes);
        assert_eq!(idx.video.codec, codec);
        assert_eq!(
            idx.video.description, payload,
            "description = the box payload"
        );
        assert_eq!(idx.coded, Size::new(64, 36));
        assert_eq!(idx.video.timescale, 30_000);
    }
    // A codec the client never decodes is refused as the client's, not misnamed.
    // A minimal hvcC (Main, level 3.1, no parameter-set arrays).
    let hvcc = vec![
        1, 0x01, 0x60, 0, 0, 0, 0x90, 0, 0, 0, 0, 0, 93, 0xf0, 0, 0xfc, 0xfd, 0xf8, 0xf8, 0, 0,
        0x0f, 0,
    ];
    let hevc = synthetic(CodecConfig::Hevc { hvcc }, 2, 1);
    let e = open_proxy(&mut whole(&hevc)).unwrap_err();
    assert_eq!(e.code, "CODEC_UNAVAILABLE");
    assert_eq!(e.details["direction"], "decode");
    assert_eq!(e.details["where"], "client");
}

/// A video-only file of `frames` synthetic samples (sample `i`'s bytes all `i`), keyframe
/// every `keyint`, 30 fps.
fn synthetic(config: CodecConfig, frames: u32, keyint: u32) -> Vec<u8> {
    let mut w = Mp4Writer::new(Cursor::new(Vec::new()), Mp4Options::default()).unwrap();
    let t = w
        .add_video(VideoTrackConfig {
            config,
            coded: Size::new(64, 36),
            timescale: 30_000,
            rotation: Rotation::R0,
            pixel_aspect: Rational::from_int(1),
            colour: ColourTags::BT709,
            hdr: None,
        })
        .unwrap();
    for i in 0..frames {
        let at = i as i64 * 1000;
        w.write(
            t,
            &vec![i as u8; 100 + i as usize],
            at,
            at,
            1000,
            i % keyint == 0,
        )
        .unwrap();
    }
    w.finish().unwrap().into_inner()
}

#[test]
fn chunk_bytes_equal_native_demux() {
    let bytes = av1_clip(40, 10, false, Rotation::R0);
    let mut file = SparseFile::new(bytes.len() as u64);
    let (idx, _) = serve(&bytes, &mut file, |f| open_proxy(f).unwrap());
    let mut native = Demuxer::open(Cursor::new(bytes.clone()), &Limits::default()).unwrap();
    let v = native.video().cloned().unwrap();
    assert_eq!(idx.video.samples, v.sample_count() as u64);
    let mut buf = Vec::new();
    for n in 0..v.sample_count() {
        let (c, _) = serve(&bytes, &mut file, |f| chunk(f, &idx, n as u64).unwrap());
        native.read_sample(v.track, n as u32, &mut buf).unwrap();
        let s = v.sample(n).unwrap();
        assert_eq!(c.data, buf, "sample {n}");
        assert_eq!(c.key, s.keyframe, "sample {n}");
        assert_eq!(c.key, n % 10 == 0, "sample {n}");
        // 30 fps: 33 333 µs a frame (floored), pts strictly increasing.
        assert_eq!(c.pts_us, n as i64 * 1_000_000 / 30, "sample {n}");
        assert!(
            (33_333..=33_334).contains(&c.dur_us),
            "sample {n}: {}",
            c.dur_us
        );
    }
    // The chunks decode: dav1d over what the sparse file served.
    let mut dec = open_decoder(&DecoderConfig::new(&v), &ProbeResult::software_only()).unwrap();
    let mut ids = Vec::new();
    for n in 0..v.sample_count() {
        let c = ready(chunk(&mut file, &idx, n as u64).unwrap());
        dec.send(&c.data, c.pts_us).unwrap();
        while let Some(f) = dec.receive().unwrap() {
            ids.push(frame_id(&f));
        }
    }
    dec.finish().unwrap();
    while let Some(f) = dec.receive().unwrap() {
        ids.push(frame_id(&f));
    }
    assert_eq!(ids, (0..40).map(Some).collect::<Vec<_>>());
    // Out of range is typed.
    assert_eq!(
        chunk(&mut file, &idx, 40).unwrap_err().code,
        "INVALID_RANGE"
    );
}

fn frame_id(f: &fin_codecs::DecodedFrame) -> Option<u32> {
    let p = &f.planes[0];
    let y: Vec<u8> = (0..p.height).flat_map(|r| p.row(r, 1).to_vec()).collect();
    read_id_y(&y, f.size.width, f.size.height)
}

#[test]
fn sparse_file_lru_bound() {
    const MIB: u64 = 1 << 20;
    let len = 200 * MIB;
    let mut f = SparseFile::new(len);
    let piece = vec![7u8; MIB as usize];
    // 70 separate 1 MiB pieces (gaps between them): only 64 MiB may stay.
    for k in 0..70u64 {
        f.insert(k * 2 * MIB, &piece).unwrap();
        // Piece 0 is read after every insert: the most recently used is never dropped.
        let mut b = [0u8; 16];
        f.seek(SeekFrom::Start(0)).unwrap();
        f.read_exact(&mut b).unwrap();
        assert!(f.held() <= MAX_HELD, "{} held after piece {k}", f.held());
    }
    assert_eq!(f.held(), MAX_HELD);
    assert!(f.covers(0, MIB), "the piece read last stays");
    assert!(
        f.covers(69 * 2 * MIB, 69 * 2 * MIB + MIB),
        "the newest stays"
    );
    // The least recently used go first: pieces 1..=6.
    for k in 1..=6u64 {
        assert!(
            !f.covers(k * 2 * MIB, k * 2 * MIB + 1),
            "piece {k} should be dropped"
        );
    }
    assert!(f.covers(7 * 2 * MIB, 7 * 2 * MIB + MIB));
    // Ranges stay sorted and merged: overlapping and adjacent inserts join one span.
    let mut g = SparseFile::new(10 * MIB);
    g.insert(100, &[1; 100]).unwrap();
    g.insert(300, &[3; 100]).unwrap();
    g.insert(150, &[2; 200]).unwrap();
    g.insert(400, &[4; 10]).unwrap();
    assert_eq!(g.ranges(), vec![(100, 410)]);
    let mut b = vec![0u8; 310];
    g.seek(SeekFrom::Start(100)).unwrap();
    g.read_exact(&mut b).unwrap();
    // What was held first stays (the file's bytes never change); the gap is filled.
    assert!(b[..100].iter().all(|&x| x == 1));
    assert!(b[100..200].iter().all(|&x| x == 2));
    assert!(b[200..300].iter().all(|&x| x == 3));
    assert!(b[300..].iter().all(|&x| x == 4));
    // A read of a missing range fails and names it.
    g.seek(SeekFrom::Start(500)).unwrap();
    assert!(g.read_exact(&mut [0u8; 8]).is_err());
    assert_eq!(g.missing(), Some(NeedBytes { from: 500, to: 508 }));
    // Bytes past the file's end are refused.
    assert_eq!(
        g.insert(10 * MIB - 1, &[0; 2]).unwrap_err().code,
        "INVALID_RANGE"
    );
}

/// A proxy of recipe v2: the AV1 clip's samples, and a 1 s stereo 440 Hz tone encoded by
/// libopus and muxed with its priming as the edit's media time and the sent samples as its
/// segment (6C Decision 22).
fn proxy_v2(video: &[u8]) -> (Vec<u8>, u32, u64) {
    const RATE: u32 = 48_000;
    let sent = RATE as u64 - 77;
    let mut enc = open_audio_encoder(
        &AudioEncoderConfig {
            codec: AudioCodec::Opus,
            rate: RATE,
            channels: 2,
            bitrate: 96_000,
        },
        EncodePurpose::Proxy,
    )
    .unwrap();
    let frame = enc.frame_size() as u64;
    let mut packets = Vec::new();
    let mut at = 0u64;
    while at < sent {
        let n = frame.min(sent - at);
        let pcm: Vec<f32> = (at..at + n)
            .flat_map(|i| {
                let s = (i as f32 * 440.0 * std::f32::consts::TAU / RATE as f32).sin() * 0.25;
                [s, s]
            })
            .collect();
        enc.send(&pcm, at as i64).unwrap();
        while let Some(p) = enc.receive().unwrap() {
            packets.push(p.data);
        }
        at += n;
    }
    let len = enc.finish().unwrap();
    while let Some(p) = enc.receive().unwrap() {
        packets.push(p.data);
    }
    assert_eq!(len.valid, sent);
    let mut d = Demuxer::open(Cursor::new(video.to_vec()), &Limits::default()).unwrap();
    let v = d.video().cloned().unwrap();
    let mut w = Mp4Writer::new(
        Cursor::new(Vec::new()),
        Mp4Options {
            moov_reserve: (64 << 10) + 24 * (v.sample_count() + packets.len()) as u64,
            ..Mp4Options::default()
        },
    )
    .unwrap();
    let vt = w
        .add_video(VideoTrackConfig {
            config: v.config.clone(),
            coded: v.coded,
            timescale: v.table.timescale(),
            rotation: Rotation::R0,
            pixel_aspect: Rational::from_int(1),
            colour: ColourTags::BT709,
            hdr: None,
        })
        .unwrap();
    let at = w
        .add_audio(AudioTrackConfig {
            config: enc.config(),
            sample_rate: RATE,
            channels: 2,
            priming: len.priming,
            presented: Some(len.valid),
        })
        .unwrap();
    let (mut buf, mut next) = (Vec::new(), 0usize);
    for n in 0..v.sample_count() {
        let s = v.sample(n).unwrap();
        d.read_sample(v.track, n as u32, &mut buf).unwrap();
        w.write(vt, &buf, s.cts, s.dts, s.duration, s.keyframe)
            .unwrap();
        // Interleave: the audio up to this frame's end.
        let end = (s.dts + s.duration as i64) as u64 * RATE as u64 / v.table.timescale() as u64;
        while next < packets.len() && next as u64 * frame < end {
            let t = (next as u64 * frame) as i64;
            w.write(at, &packets[next], t, t, frame as u32, true)
                .unwrap();
            next += 1;
        }
    }
    while next < packets.len() {
        let t = (next as u64 * frame) as i64;
        w.write(at, &packets[next], t, t, frame as u32, true)
            .unwrap();
        next += 1;
    }
    (w.finish().unwrap().into_inner(), len.priming, len.valid)
}

#[test]
fn opus_track_priming_and_segment() {
    let (bytes, priming, valid) = proxy_v2(&av1_clip(30, 15, false, Rotation::R0));
    let mut file = SparseFile::new(bytes.len() as u64);
    let (idx, _) = serve(&bytes, &mut file, |f| open_proxy(f).unwrap());
    let a = idx.audio.clone().expect("the Opus track");
    assert_eq!(a.track.codec, "opus");
    assert_eq!(a.track.timescale, 48_000);
    assert_eq!((a.sample_rate, a.channels), (48_000, 2));
    assert!(priming > 0, "libopus has a lookahead");
    assert_eq!(a.priming, priming, "the edit's media time");
    assert_eq!(a.segment, valid, "the edit's segment duration");
    // OpusHead (RFC 7845 §5.1, little-endian) from dOps (big-endian).
    let h = &a.track.description;
    assert_eq!(h.len(), 19);
    assert_eq!(&h[..8], b"OpusHead");
    assert_eq!(h[8], 1, "version");
    assert_eq!(h[9], 2, "channels");
    assert_eq!(
        u16::from_le_bytes([h[10], h[11]]) as u32,
        priming,
        "pre-skip"
    );
    assert_eq!(u32::from_le_bytes([h[12], h[13], h[14], h[15]]), 48_000);
    assert_eq!(&h[16..19], &[0, 0, 0], "gain 0, mapping family 0");
    // Audio packets read back as the native demuxer reads them.
    let mut native = Demuxer::open(Cursor::new(bytes.clone()), &Limits::default()).unwrap();
    let t = native.audio().cloned().unwrap();
    assert_eq!(a.track.samples, t.sample_count() as u64);
    let mut buf = Vec::new();
    for n in [0usize, 1, t.sample_count() - 1] {
        let (c, _) = serve(&bytes, &mut file, |f| {
            demux::audio_chunk(f, &idx, n as u64).unwrap()
        });
        native.read_sample(t.track, n as u32, &mut buf).unwrap();
        assert_eq!(c.data, buf, "packet {n}");
        assert_eq!(
            c.pts_us,
            (n as i64 * 20_000),
            "20 ms packets, before the edit"
        );
    }
    // The dOps → OpusHead conversion keeps a family-1 table.
    let dops = [
        0u8, 6, 0x01, 0x38, 0, 0, 0xbb, 0x80, 0xff, 0xfe, 1, 4, 2, 0, 4, 1, 2, 3, 5,
    ];
    let head = demux::opus_head(&dops).unwrap();
    assert_eq!(
        &head[8..19],
        &[1, 6, 0x38, 0x01, 0x80, 0xbb, 0, 0, 0xfe, 0xff, 1]
    );
    assert_eq!(&head[19..], &[4, 2, 0, 4, 1, 2, 3, 5]);
    assert_eq!(demux::opus_head(&[0, 2]).unwrap_err().code, "MEDIA_CORRUPT");
}

/// A table of `pts` (ticks at 1000/s), each frame lasting to the next (the last 10 ticks).
fn table(pts: &[i64]) -> SampleTable {
    let frames = pts
        .iter()
        .enumerate()
        .map(|(i, &p)| fin_media::FrameEntry {
            pts: p,
            ct: p,
            duration: pts.get(i + 1).map_or(10, |n| (n - p) as u32),
            keyframe: i == 0,
            decode_index: i as u32,
            offset: 0,
            size: 1,
        })
        .collect();
    SampleTable::new(1000, frames).unwrap()
}

#[test]
fn frame_at_midpoint_ties_go_earlier() {
    let t = table(&[0, 10, 30, 60]);
    let bin = table_bin::encode(&t);
    let s = |n: i64, d: i64| Rational::new(n, d).unwrap();
    // Midpoints 5, 20, 45 ms: at a midpoint the earlier frame; just past it the later.
    for (at, want) in [
        (s(0, 1), 0),
        (s(5, 1000), 0),
        (s(5001, 1_000_000), 1),
        (s(20, 1000), 1),
        (s(20_001, 1_000_000), 2),
        (s(45, 1000), 2),
        (s(45_001, 1_000_000), 3),
        (s(1, 1), 3),
    ] {
        let got = source_frame(&bin, at).unwrap();
        assert_eq!(got.index, want, "at {at:?}");
        assert_eq!(got, frame_at(&t, at), "the one rule (spec §10.2)");
    }
    assert!(source_frame(&bin, s(-1, 1000)).unwrap().out_of_range);
    assert!(source_frame(&bin, s(70, 1000)).unwrap().out_of_range);
    let st = SourceTable::from_bin(&bin).unwrap();
    assert_eq!(st.proxy_sample(s(21, 1000)), 2);
    assert_eq!(
        source_frame(b"nope", s(0, 1)).unwrap_err().code,
        "MEDIA_CORRUPT"
    );
}

#[test]
fn vfr_table_maps_proxy_index_to_original() {
    // The original: VFR (durations 1, 1, 2, 1, 3 frames) and rotated; its `table.bin` is what
    // the proxy entry stores. The proxy: one CFR frame per original frame in presentation
    // order (spec §7.1), every frame a keyframe so each decodes alone.
    let original = av1_clip(15, 15, true, Rotation::R90);
    let d = Demuxer::open(Cursor::new(original), &Limits::default()).unwrap();
    assert!(d.info().video.as_ref().unwrap().vfr);
    let table = d.video().unwrap().table.clone();
    let bin = table_bin::encode(&table);
    let proxy = av1_clip(15, 1, false, Rotation::R0);
    let mut file = whole(&proxy);
    let idx = ready(open_proxy(&mut file).unwrap());
    let v = Demuxer::open(Cursor::new(proxy.clone()), &Limits::default())
        .unwrap()
        .video()
        .cloned()
        .unwrap();
    let st = SourceTable::from_bin(&bin).unwrap();
    for i in 0..table.len() {
        // A time inside frame i (its pts plus a third of its duration), in seconds.
        let f = table.frames()[i];
        let at =
            Rational::new(f.pts * 3 + f.duration as i64, 3 * table.timescale() as i64).unwrap();
        let sample = st.proxy_sample(at);
        assert_eq!(sample, i as u64, "original frame {i}");
        let c = ready(chunk(&mut file, &idx, sample).unwrap());
        let mut dec = open_decoder(&DecoderConfig::new(&v), &ProbeResult::software_only()).unwrap();
        dec.send(&c.data, 0).unwrap();
        dec.finish().unwrap();
        let mut got = None;
        while let Some(fr) = dec.receive().unwrap() {
            got = frame_id(&fr);
        }
        assert_eq!(
            got,
            Some(i as u32),
            "the proxy's sample {sample} shows original frame {i}"
        );
    }
}

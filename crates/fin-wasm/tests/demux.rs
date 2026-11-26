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
use fin_container::mux::knobs::FileKnobs;
use fin_container::testing::webm_writer;
use fin_container::{
    AudioTrackConfig, CodecConfig, Demuxer, Limits, Mp4Options, Mp4Writer, VideoTrackConfig,
};
use fin_core::Rational;
use fin_media::backend::EncodePurpose;
use fin_media::jobs::ProxyTier;
use fin_media::table_bin;
use fin_media::testing::read_id_y;
use fin_media::{AudioCodec, ColourTags, Rotation, SampleTable, Size, frame_at};
use fin_wasm::core::demux::{
    self, FIRST_FETCH, MAX_HELD, NeedBytes, ProxyIndex, SparseFile, Step, chunk, open_proxy,
};
use fin_wasm::core::frames::{SourceTable, source_frame};
use fin_wasm::core::gop::{Ahead, gops, plan};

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
    // Larger than the first fetch, so the media past the `moov` is never fetched by `open`.
    let bytes = pattern_clip(&ClipSpec {
        frames: 48,
        keyint: 12,
        size: Size::new(640, 360),
        crf: 4,
        ..ClipSpec::default()
    })
    .expect("SVT-AV1 encodes the pattern");
    assert!(
        bytes.len() as u64 > FIRST_FETCH,
        "the clip is {} bytes",
        bytes.len()
    );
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
    assert!(
        pieces > 1,
        "the moov spans more than one 64 KiB piece: {pieces}"
    );
    assert_eq!(idx, index_of(&bytes), "the same index as the whole file");
    assert_eq!(idx.video.samples, 48);
    assert!(
        idx.video.codec.starts_with("av01.0."),
        "{}",
        idx.video.codec
    );
    assert!(idx.audio.is_none());
    // The moov came in without the media: the last sample's bytes are asked for, exactly.
    let last = idx.video_samples().last().copied().unwrap();
    let end = last.offset + last.size as u64;
    assert!(last.offset > FIRST_FETCH && !file.covers(last.offset, end));
    assert_eq!(
        chunk(&mut file, &idx, 47).unwrap(),
        Step::Need(NeedBytes {
            from: last.offset,
            to: end
        })
    );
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
    // 12-bit only on Professional (seq_profile 2) with high_bitdepth and twelve_bit; elsewhere
    // the twelve_bit flag is not read (AV1 §5.5.2) and high_bitdepth means 10-bit.
    let av1 = |b: [u8; 4]| {
        demux::video_codec(&CodecConfig::Av1 { av1c: b.to_vec() })
            .unwrap()
            .0
    };
    assert_eq!(av1([0x81, 0x48, 0x6c, 0]), "av01.2.08M.12");
    assert_eq!(av1([0x81, 0x48, 0x4c, 0]), "av01.2.08M.10");
    assert_eq!(av1([0x81, 0x08, 0x6c, 0]), "av01.0.08M.10");
    assert_eq!(av1([0x81, 0x28, 0x60, 0]), "av01.1.08M.10");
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
    // Pre-skip 0: our code trims the priming (Decision 13), the decoder must not trim it again.
    assert_eq!(u16::from_le_bytes([h[10], h[11]]), 0, "pre-skip");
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
    assert_eq!(&head[8..19], &[1, 6, 0, 0, 0x80, 0xbb, 0, 0, 0xfe, 0xff, 1]);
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

/// A video-only AV1-labelled file: `frames` samples of `size` bytes, `duration` ticks each at
/// `timescale`, muxed with `opts`.
fn muxed(opts: Mp4Options, frames: u32, size: usize, timescale: u32, duration: u32) -> Vec<u8> {
    let mut w = Mp4Writer::new(Cursor::new(Vec::new()), opts).unwrap();
    let t = w
        .add_video(VideoTrackConfig {
            config: CodecConfig::Av1 {
                av1c: vec![0x81, 0x08, 0x0c, 0x00],
            },
            coded: Size::new(64, 36),
            timescale,
            rotation: Rotation::R0,
            pixel_aspect: Rational::from_int(1),
            colour: ColourTags::BT709,
            hdr: None,
        })
        .unwrap();
    for i in 0..frames {
        let at = i as i64 * duration as i64;
        w.write(t, &vec![i as u8; size], at, at, duration, i % 4 == 0)
            .unwrap();
    }
    w.finish().unwrap().into_inner()
}

fn fragmented(every: u32) -> Mp4Options {
    Mp4Options {
        knobs: FileKnobs {
            fragment_every: Some(every),
        },
        ..Mp4Options::default()
    }
}

#[test]
fn open_refuses_fragmented_and_webm() {
    // Proxies are never fragmented (recipe v2 writes one `moov` first) nor WebM.
    let frag = muxed(fragmented(4), 12, 1000, 30_000, 1000);
    assert!(
        Demuxer::open(Cursor::new(frag.clone()), &Limits::default())
            .unwrap()
            .info()
            .fragmented
    );
    let e = open_proxy(&mut whole(&frag)).unwrap_err();
    assert_eq!(e.code, "UNSUPPORTED_CONTAINER", "{e:?}");
    assert_eq!(e.details["fragmented"], true);
    let track = webm_writer::Track {
        private: Some(vec![0x81, 0x08, 0x0c, 0x00]),
        ..webm_writer::Track::video(1, "V_AV1", 64, 36)
    };
    let blocks: Vec<_> = (0..8)
        .map(|i| webm_writer::Block::simple(1, i * 33, i % 4 == 0, vec![i as u8; 100]))
        .collect();
    let webm = webm_writer::write(&webm_writer::Options::default(), &[track], &blocks);
    let e = open_proxy(&mut whole(&webm)).unwrap_err();
    assert_eq!(e.code, "UNSUPPORTED_CONTAINER", "{e:?}");
    assert_eq!(e.details["container"], "webm");
}

#[test]
fn open_budget_refuses_endless_fetching() {
    // A fragment per 200 KiB sample: `open` walks every `moof` from byte 0 on each call, and
    // with a 1 MiB cap the LRU would evict the file's start to hold the next `moof` forever.
    // Past half the cap the open is refused instead.
    let bytes = muxed(fragmented(1), 40, 200 << 10, 30_000, 1000);
    let cap = 1 << 20;
    let mut file = SparseFile::with_cap(bytes.len() as u64, cap);
    let mut rounds = 0;
    let e = loop {
        match open_proxy(&mut file) {
            Err(e) => break e,
            Ok(Step::Ready(_)) => panic!("a fragmented file opened"),
            Ok(Step::Need(NeedBytes { from, .. })) => {
                let at = from / PIECE * PIECE;
                let end = (at + PIECE).min(bytes.len() as u64);
                file.insert(at, &bytes[at as usize..end as usize]).unwrap();
                rounds += 1;
                assert!(rounds < 1_000, "open never settles");
            }
        }
    };
    assert_eq!(e.code, "MEDIA_LIMIT", "{e:?}");
    assert_eq!(e.details["limit"], "openBytes");
    assert_eq!(e.details["max"], cap / 2);
    assert!(file.held() <= cap / 2);
}

#[test]
fn chunk_time_overflow_is_corrupt() {
    // Timescale 1, every sample u32::MAX s: past ~2147 samples the pts in µs leaves i64.
    let bytes = muxed(Mp4Options::default(), 2200, 1, 1, u32::MAX);
    let mut file = whole(&bytes);
    let idx = ready(open_proxy(&mut file).unwrap());
    let first = ready(chunk(&mut file, &idx, 0).unwrap());
    assert_eq!(
        (first.pts_us, first.dur_us),
        (0, u32::MAX as u64 * 1_000_000)
    );
    let e = chunk(&mut file, &idx, 2199).unwrap_err();
    assert_eq!(e.code, "MEDIA_CORRUPT", "{e:?}");
    assert_eq!(e.details["sample"], 2199);
    // The index is not truncated on a 32-bit target either: a huge sample clamps to the last.
    assert_eq!(idx.keyframe_at_or_before(u64::MAX), 2196);
}

#[test]
fn gop_plan_spans_interleaved_audio() {
    // A recipe v2 proxy: 2 s of video (GOPs of 15) with the Opus track's chunks between the
    // video chunks. Consecutive GOPs coalesce across those gaps (the audio rides along).
    let (bytes, _, _) = proxy_v2(&av1_clip(60, 15, false, Rotation::R0));
    let idx = index_of(&bytes);
    let all = gops(&idx);
    assert_eq!(all.len(), 4);
    let audio = idx.audio_samples();
    assert!(
        all.windows(2).any(|w| audio
            .iter()
            .any(|a| a.offset >= w[0].to && a.offset < w[1].from)),
        "audio sits between GOPs: {all:?}"
    );
    let spans = plan(&idx, 20, Ahead::for_tier(ProxyTier::Preview));
    assert_eq!(spans.len(), 1, "{spans:?}");
    let s = spans[0];
    assert_eq!((s.first_sample, s.last_sample), (15, 59));
    assert_eq!((s.from, s.to), (all[1].from, all[3].to));
    let inside = audio
        .iter()
        .filter(|a| a.offset >= s.from && a.offset + a.size as u64 <= s.to)
        .count();
    assert!(inside > 0, "the interleaved audio is inside the span");
    // From 0, 2 GOPs ahead (the 540 rule) is GOPs 0..=2, one fetch.
    let spans = plan(&idx, 0, Ahead::Gops(2));
    assert_eq!(spans.len(), 1, "{spans:?}");
    assert_eq!((spans[0].first_sample, spans[0].last_sample), (0, 44));
}

/// The browser reads a proxy at 10 M samples a track, below the workers' 16 Mi (#224): a track
/// past it is `MEDIA_LIMIT` at 10 M, refused before its table is expanded.
#[test]
fn a_proxy_past_ten_million_samples_is_refused_here() {
    assert_eq!(
        fin_wasm::core::demux::proxy_limits(),
        fin_container::Limits {
            max_samples: 10_000_000,
            ..fin_container::Limits::default()
        }
    );
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("long.mp4");
    fin_probe::fixtures::write_sample_table_mp4(&path, 10_000_001);
    let bytes = std::fs::read(&path).unwrap();
    let e = open_proxy(&mut whole(&bytes)).unwrap_err();
    assert_eq!(e.code, "MEDIA_LIMIT", "{e:?}");
    assert_eq!(e.details["limit"], "maxSamples", "{e:?}");
    assert_eq!(e.details["max"], 10_000_000, "{e:?}");
}

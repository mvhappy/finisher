//! libvpx VP9 decode on Linux (6B-2 plan Task 9): every committed libvpx test vector decodes
//! to libvpx's own `.md5` (profiles 0 and 2; profile 1 is refused `reason: chroma`), a cut frame
//! is `DECODE_FAILED`, more threads give the same pictures as one, `FrameReader` seeks, and a
//! vector re-muxed into MP4 and into WebM by the test decodes in exactly its frame order. The
//! hostile-input rows (the 6B-2 Batch C review) write their packets with `testing::vp9`: a
//! picture over `max_pixels` in any frame of a packet (an inter frame's too, written out or a
//! reference's), a 12-bit or 4:4:4 frame anywhere in a superframe, a corrupt superframe index, a
//! frame after the first with no index, and a flush that must forget the references.
//! libvpx is built for Linux x86_64 only (aarch64 is gated off until it can be built and tested).
#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;

use fin_codecs::testing::vp9::{self, InterSize};
use fin_codecs::vpx::{LibvpxBackend, VpxDecoder};
use fin_codecs::{
    DecodeThreads, DecodedFrame, DecoderBackend, DecoderConfig, FrameReader, ProbeResult,
    VideoDecoder, open_decoder,
};
use fin_container::testing::webm_writer::{self, Block, Track};
use fin_container::{Demuxer, Limits, Mp4Options, Mp4Writer, VideoTrack, VideoTrackConfig};
use fin_core::{CoreError, Rational};
use fin_media::jobs::Profile;
use fin_media::{Chroma, PixelFormat, Rotation, VideoCodec};
use md5::{Digest, Md5};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/vp9")
}

fn caps() -> ProbeResult {
    ProbeResult::new(vec![Arc::new(LibvpxBackend)], vec![])
}

fn vectors() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.ends_with(".webm"))
        .collect();
    v.sort();
    v
}

/// The `.md5` file's per-frame sums, in output order.
fn md5s(name: &str) -> Vec<String> {
    std::fs::read_to_string(dir().join(format!("{name}.md5")))
        .unwrap()
        .lines()
        .filter_map(|l| l.split_whitespace().next().map(String::from))
        .collect()
}

/// libvpx's test MD5 of a picture (`test/md5_helper.h`): every plane's rows, `width` samples a
/// row (chroma rounded up), 2 bytes a sample for high bit depth (little-endian, as stored).
fn md5(f: &DecodedFrame) -> String {
    let bytes = match f.format {
        PixelFormat::I420 => 1,
        PixelFormat::I420p10 => 2,
        other => panic!("unexpected {other:?}"),
    };
    let mut h = Md5::new();
    for p in &f.planes {
        for y in 0..p.height {
            h.update(p.row(y, bytes));
        }
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn demux(name: &str) -> (Demuxer<Cursor<Vec<u8>>>, VideoTrack) {
    let bytes = std::fs::read(dir().join(name)).unwrap();
    let d = Demuxer::open(Cursor::new(bytes), &Limits::default()).unwrap();
    let track = d.video().expect("a video track").clone();
    (d, track)
}

fn packets(name: &str) -> (VideoTrack, Vec<Vec<u8>>) {
    let (mut d, track) = demux(name);
    let mut out = Vec::new();
    for i in 0..track.sample_count() {
        let mut buf = Vec::new();
        d.read_sample(track.track, i as u32, &mut buf).unwrap();
        out.push(buf);
    }
    (track, out)
}

/// Every packet in decode order through `dec`, then the end of the stream: the frames out.
fn decode_all(
    dec: &mut dyn VideoDecoder,
    packets: &[Vec<u8>],
) -> Result<Vec<DecodedFrame>, CoreError> {
    let mut out = Vec::new();
    for (i, p) in packets.iter().enumerate() {
        dec.send(p, i as i64)?;
        while let Some(f) = dec.receive()? {
            out.push(f);
        }
    }
    dec.finish()?;
    while let Some(f) = dec.receive()? {
        out.push(f);
    }
    Ok(out)
}

fn open(track: &VideoTrack, threads: DecodeThreads) -> Box<dyn VideoDecoder> {
    LibvpxBackend
        .open(&DecoderConfig {
            threads,
            ..DecoderConfig::new(track)
        })
        .unwrap()
}

#[test]
fn every_vector_decodes_to_its_md5() {
    let names = vectors();
    assert!(names.len() >= 16, "{names:?}");
    for name in &names {
        let (track, pk) = packets(name);
        let mut dec = open(&track, DecodeThreads::SINGLE);
        let got = decode_all(dec.as_mut(), &pk);
        if name.starts_with("vp91-") {
            // Profile 1 (4:4:4): refused before decoding.
            let e = got.expect_err(name);
            assert_eq!(e.code, "CODEC_UNAVAILABLE", "{name}: {e:?}");
            assert_eq!(e.details["reason"], "chroma", "{name}");
            assert_eq!(e.details["backend"], "libvpx", "{name}");
            assert_eq!(e.details["profile"], 1, "{name}");
            continue;
        }
        let frames = got.unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let want = md5s(name);
        let sums: Vec<String> = frames.iter().map(md5).collect();
        assert_eq!(sums, want, "{name}");
        assert!(frames.iter().all(|f| !f.hw), "{name}");
        let format = if name.starts_with("vp92-") {
            PixelFormat::I420p10
        } else {
            PixelFormat::I420
        };
        assert!(frames.iter().all(|f| f.format == format), "{name}");
        // Frames come out in send order, one a shown frame (pts as sent).
        let pts: Vec<i64> = frames.iter().map(|f| f.pts).collect();
        assert!(pts.windows(2).all(|w| w[0] < w[1]), "{name}: {pts:?}");
    }
}

#[test]
fn profile1_refused_chroma() {
    let (track, pk) = packets("vp91-2-04-yuv444.webm");
    let mut dec = open(&track, DecodeThreads::SINGLE);
    let e = dec.send(&pk[0], 0).unwrap_err();
    assert_eq!(e.code, "CODEC_UNAVAILABLE");
    assert_eq!(e.details["reason"], "chroma");
    assert_eq!(e.details["codec"], "vp9");
    // The backend does not claim a 4:4:4 or 12-bit stream (the registry passes it by).
    let s = |profile, bit_depth, chroma| fin_codecs::StreamDesc {
        codec: VideoCodec::Vp9,
        profile,
        bit_depth,
        chroma,
    };
    assert!(LibvpxBackend.decodes(&s(Some(Profile::Profile0), 8, Chroma::Yuv420)));
    assert!(LibvpxBackend.decodes(&s(Some(Profile::Profile2), 10, Chroma::Yuv420)));
    assert!(LibvpxBackend.decodes(&s(None, 8, Chroma::Yuv420)));
    assert!(!LibvpxBackend.decodes(&s(Some(Profile::Other), 8, Chroma::Yuv444)));
    assert!(!LibvpxBackend.decodes(&s(Some(Profile::Profile2), 12, Chroma::Yuv420)));
    let av1 = fin_codecs::StreamDesc {
        codec: VideoCodec::Av1,
        ..s(None, 8, Chroma::Yuv420)
    };
    assert!(!LibvpxBackend.decodes(&av1));
    assert_eq!(LibvpxBackend.entry().name, "libvpx");
    assert!(!LibvpxBackend.hw());
}

#[test]
fn truncated_frame_is_decode_failed() {
    let (track, pk) = packets("vp90-2-03-deltaq.webm");
    let key = &pk[0];
    let mut dec = open(&track, DecodeThreads::SINGLE);
    // Every cut of the keyframe fails, each on a decoder flushed after the last.
    for cut in [key.len() / 2, key.len() / 4, 3, 1] {
        dec.flush().unwrap();
        let e = dec
            .send(&key[..cut], 0)
            .and_then(|_| dec.receive())
            .expect_err(&format!("the keyframe cut to {cut} of {} bytes", key.len()));
        assert_eq!(e.code, "DECODE_FAILED", "cut {cut}: {e:?}");
        assert_eq!(e.details["backend"], "libvpx", "cut {cut}");
    }
    // The decoder is still usable: the whole stream decodes after a flush.
    dec.flush().unwrap();
    let frames = decode_all(dec.as_mut(), &pk).unwrap();
    assert_eq!(
        frames.iter().map(md5).collect::<Vec<_>>(),
        md5s("vp90-2-03-deltaq.webm")
    );
    // An empty packet is refused, not taken as libvpx's end-of-stream flush.
    assert_eq!(dec.send(&[], 9).unwrap_err().code, "DECODE_FAILED");
}

/// A superframe index libvpx refuses (a marker without its twin, a size past the packet) or
/// one whose sizes reach into the index (which libvpx takes, checking sizes against the whole
/// packet) is refused before libvpx sees the packet: no frame the header check did not read
/// decodes.
#[test]
fn corrupt_superframe_index_is_refused_before_libvpx() {
    let (_, pk) = packets("vp90-2-03-deltaq.webm");
    let key = &pk[0];
    assert_ne!(
        key.last().unwrap() & 0xe0,
        0xc0,
        "the keyframe is no superframe"
    );
    let sf = vp9::superframe(&[key, key]);
    // The index: marker, two 4-byte sizes, marker.
    let n = sf.len();
    let mut past = sf.clone();
    past[n - 9..n - 5].copy_from_slice(&(2 * n as u32).to_le_bytes());
    let mut into = sf.clone();
    into[n - 5..n - 1].copy_from_slice(&(key.len() as u32 + 4).to_le_bytes());
    let lone = [key.as_slice(), &[0xc0]].concat();
    for (what, p) in [("past", past), ("into", into), ("lone", lone)] {
        let mut d = VpxDecoder::new(DecodeThreads::SINGLE, 1 << 20).unwrap();
        let e = d.send(&p, 0).unwrap_err();
        assert_eq!(e.code, "DECODE_FAILED", "{what}: {e:?}");
        assert_eq!(e.details["reason"], "superframeIndex", "{what}: {e:?}");
        assert_eq!(e.details["backend"], "libvpx", "{what}: {e:?}");
        assert_eq!(d.libvpx_calls(), 0, "{what}: libvpx saw the packet");
    }
}

fn limited(track: &VideoTrack, max_pixels: u32) -> Box<dyn VideoDecoder> {
    LibvpxBackend
        .open(&DecoderConfig {
            threads: DecodeThreads::SINGLE,
            max_pixels,
            ..DecoderConfig::new(track)
        })
        .unwrap()
}

#[track_caller]
fn assert_size_refused(e: &CoreError, max_pixels: u32) {
    assert_eq!(e.code, "DECODE_FAILED", "{e:?}");
    assert_eq!(e.details["reason"], "size", "{e:?}");
    assert_eq!(e.details["backend"], "libvpx", "{e:?}");
    assert_eq!(e.details["maxPixels"], max_pixels, "{e:?}");
}

/// An intra-only frame names its size with `is_kf` 0 in libvpx's peek: it is held to
/// `max_pixels` as a keyframe is, at 8 and 10 bits.
#[test]
fn intra_only_frame_over_max_pixels_is_refused() {
    let (track, _) = packets("vp90-2-03-deltaq.webm");
    let max = 640 * 480;
    for (profile, depth) in [(0, 8), (2, 10)] {
        let e = limited(&track, max)
            .send(&vp9::intra_only(profile, depth, 1024, 1024), 0)
            .unwrap_err();
        assert_size_refused(&e, max);
        assert_eq!(e.details["width"], 1024, "{e:?}");
        assert_eq!(e.details["height"], 1024, "{e:?}");
    }
    let e = limited(&track, max)
        .send(&vp9::keyframe(0, 8, 1024, 1024), 0)
        .unwrap_err();
    assert_size_refused(&e, max);
    // A header within the limit goes to libvpx, which fails on the missing rest (not on size).
    let e = limited(&track, max)
        .send(&vp9::intra_only(0, 8, 640, 480), 0)
        .unwrap_err();
    assert_ne!(e.details["reason"], "size", "{e:?}");
}

/// Only the first frame of a superframe is peeked by libvpx: the second is held to the limit
/// too.
#[test]
fn superframe_second_frame_over_max_pixels_is_refused() {
    let (track, pk) = packets("vp90-2-03-deltaq.webm");
    let key = &pk[0];
    assert_ne!(
        key.last().unwrap() & 0xe0,
        0xc0,
        "the keyframe is no superframe"
    );
    let max = track.coded.width * track.coded.height;
    for big in [
        vp9::intra_only(0, 8, 1024, 1024),
        vp9::keyframe(0, 8, 1024, 1024),
    ] {
        let sf = vp9::superframe(&[key, &big]);
        let e = limited(&track, max).send(&sf, 0).unwrap_err();
        assert_size_refused(&e, max);
    }
    // The keyframe alone decodes at its own size.
    let mut dec = limited(&track, max);
    dec.send(key, 0).unwrap();
    assert!(dec.receive().unwrap().is_some());
}

/// What libvpx says of a hand-made frame header whose buffer it took: the zero padding reads as
/// a compressed header of size 0, which `read_uncompressed_header` refuses after
/// `setup_frame_size` allocated the frame buffer.
const AFTER_ALLOCATION: (&str, &str) = ("corruptFrame", "Invalid header size");

/// A packet of an 8-bit keyframe then a 10-bit one of `max_pixels` gets both frame buffers
/// (#412): each is held to its own frame's depth, not to the first frame's.
#[test]
fn a_ten_bit_frame_after_an_eight_bit_one_is_held_to_its_own_depth() {
    let (track, pk) = packets("vp90-2-03-deltaq.webm");
    let max = 1920 * 1080;
    let ten = vp9::keyframe(2, 10, 1920, 1080);
    // A shown existing frame between them asks for no buffer: the flags stay aligned.
    let existing = vp9::existing(0, 0);
    for p in [
        vp9::superframe(&[&pk[0], &ten]),
        vp9::superframe(&[&pk[0], &existing, &ten]),
    ] {
        let e = limited(&track, max).send(&p, 0).unwrap_err();
        // libvpx fails on the hand-made frame's missing rest, after it took its buffer.
        assert_eq!(e.code, "DECODE_FAILED", "{e:?}");
        assert_ne!(e.details["reason"], "size", "{e:?}");
        assert_eq!(e.details["name"], AFTER_ALLOCATION.0, "{e:?}");
        assert_eq!(e.details["detail"], AFTER_ALLOCATION.1, "{e:?}");
    }
}

/// A decoder of `max_pixels` that has decoded `key`, which fills every reference slot.
fn after_key(key: &[u8], max_pixels: u32) -> VpxDecoder {
    let mut d = VpxDecoder::new(DecodeThreads::SINGLE, max_pixels).unwrap();
    d.send(key, 0).unwrap();
    assert!(d.receive().unwrap().is_some());
    d
}

/// An inter frame's size, written out or a reference's, is held to `max_pixels` (and each side
/// to libvpx's 16384) before libvpx sees the packet: libvpx allocates its mode-info,
/// loop-filter and motion-vector state for the size before it asks for a frame buffer.
#[test]
fn inter_frame_over_max_pixels_is_refused_before_libvpx() {
    let (_, pk) = packets("vp90-2-03-deltaq.webm");
    let key = &pk[0]; // 352×240
    for (max, w, h) in [
        // 16 times the reference a side, as far as libvpx's scaling check lets a frame grow.
        (1024 * 1024, 5632, 3840),
        // Just over 640×480, whose frame buffer the pool's byte bound admits.
        (640 * 480, 640, 640),
        // A side over 16384 within the area.
        (64 << 20, 16385, 16),
    ] {
        let inter = vp9::inter(0, 1, [0, 0, 0], InterSize::Coded(w, h));
        // An inter frame setting the profile-2 bit on this 8-bit stream (#418): libvpx ignores
        // the bit there, and so does the check.
        let spoofed = vp9::inter(2, 1, [0, 0, 0], InterSize::Coded(w, h));
        for p in [
            inter.clone(),
            vp9::superframe(&[key, &inter]),
            spoofed.clone(),
            vp9::superframe(&[key, &spoofed]),
        ] {
            let mut d = after_key(key, max);
            let calls = d.libvpx_calls();
            let e = d.send(&p, 1).unwrap_err();
            assert_size_refused(&e, max);
            assert_eq!(e.details["width"], w, "{e:?}");
            assert_eq!(e.details["height"], h, "{e:?}");
            assert_eq!(d.libvpx_calls(), calls, "libvpx saw a {w}×{h} frame");
        }
    }
    // A size from a reference within the limit goes to libvpx, which fails on the rest of the
    // hand-made frame, not on its size.
    let mut d = after_key(key, 352 * 240);
    let calls = d.libvpx_calls();
    let e = d
        .send(&vp9::inter(0, 1, [0, 1, 2], InterSize::Ref(1)), 1)
        .unwrap_err();
    assert_ne!(e.details["reason"], "size", "{e:?}");
    assert_eq!(d.libvpx_calls(), calls + 1);
    // A reference no frame has filled (a new decoder, or one flushed) is refused too.
    let mut fresh = VpxDecoder::new(DecodeThreads::SINGLE, 1 << 20).unwrap();
    let mut flushed = after_key(key, 1 << 20);
    flushed.flush().unwrap();
    let calls = flushed.libvpx_calls();
    for (d, before) in [(&mut fresh, 0), (&mut flushed, calls)] {
        let e = d
            .send(&vp9::inter(0, 1, [0, 0, 0], InterSize::Ref(0)), 0)
            .unwrap_err();
        assert_eq!(e.code, "DECODE_FAILED", "{e:?}");
        assert_eq!(e.details["reason"], "reference", "{e:?}");
        assert_eq!(d.libvpx_calls(), before);
    }
}

/// libvpx decodes a packet with no superframe index frame after frame to its end; the decoder
/// sends it as a superframe of the one frame its header check read, so a frame after it is
/// never decoded.
#[test]
fn a_frame_after_the_first_without_an_index_is_not_decoded() {
    let (track, pk) = packets("vp90-2-03-deltaq.webm");
    let max = track.coded.width * track.coded.height;
    let packet = [pk[0].as_slice(), &vp9::intra_only(0, 8, 4096, 4096)].concat();
    let mut d = limited(&track, max);
    d.send(&packet, 0).unwrap();
    let f = d.receive().unwrap().expect("the keyframe");
    assert_eq!(md5(&f), md5s("vp90-2-03-deltaq.webm")[0]);
    assert!(d.receive().unwrap().is_none());
}

/// Every vector decodes with `max_pixels` its largest picture, and one pixel less refuses it:
/// the limit is exact, never short of a picture within it.
#[test]
fn every_vector_decodes_within_its_own_pixel_limit() {
    for name in vectors().iter().filter(|n| !n.starts_with("vp91-")) {
        let (track, pk) = packets(name);
        let frames = decode_all(open(&track, DecodeThreads::SINGLE).as_mut(), &pk).unwrap();
        let max = frames
            .iter()
            .map(|f| f.size.width * f.size.height)
            .max()
            .unwrap();
        let got = decode_all(limited(&track, max).as_mut(), &pk)
            .unwrap_or_else(|e| panic!("{name} at {max} pixels: {e:?}"));
        assert_eq!(
            got.iter().map(md5).collect::<Vec<_>>(),
            md5s(name),
            "{name}"
        );
        let e = decode_all(limited(&track, max - 1).as_mut(), &pk).unwrap_err();
        assert_size_refused(&e, max - 1);
    }
}

/// 12-bit (profile 2 or 3) and 4:4:4 (profile 1) frames are refused from their headers before
/// libvpx decodes anything, wherever they sit in a superframe.
#[test]
fn twelve_bit_and_444_refused_in_every_frame() {
    let (track, pk) = packets("vp90-2-03-deltaq.webm");
    let key = &pk[0];
    let twelve = [
        vp9::keyframe(2, 12, 64, 64),
        vp9::intra_only(2, 12, 64, 64),
        vp9::superframe(&[key, &vp9::intra_only(2, 12, 64, 64)]),
    ];
    for p in &twelve {
        let e = open(&track, DecodeThreads::SINGLE).send(p, 0).unwrap_err();
        assert_eq!(e.code, "CODEC_UNAVAILABLE", "{e:?}");
        assert_eq!(e.details["reason"], "bitDepth", "{e:?}");
        assert_eq!(e.details["bitDepth"], 12, "{e:?}");
    }
    let e = open(&track, DecodeThreads::SINGLE)
        .send(&vp9::superframe(&[key, &vp9::keyframe(1, 8, 64, 64)]), 0)
        .unwrap_err();
    assert_eq!(e.code, "CODEC_UNAVAILABLE", "{e:?}");
    assert_eq!(e.details["reason"], "chroma", "{e:?}");
    assert_eq!(e.details["profile"], 1, "{e:?}");
    // A 10-bit header passes to libvpx, which fails on the missing rest, not on the depth.
    let e = open(&track, DecodeThreads::SINGLE)
        .send(&vp9::keyframe(2, 10, 64, 64), 0)
        .unwrap_err();
    assert_eq!(e.code, "DECODE_FAILED", "{e:?}");
}

/// What each packet gave: its shown frames' sums, or the error's code.
fn per_packet(dec: &mut dyn VideoDecoder, packets: &[Vec<u8>]) -> Vec<Result<Vec<String>, String>> {
    let mut out = Vec::new();
    for (i, p) in packets.iter().enumerate() {
        let mut one = || -> Result<Vec<String>, CoreError> {
            dec.send(p, i as i64)?;
            let mut sums = Vec::new();
            while let Some(f) = dec.receive()? {
                sums.push(md5(&f));
            }
            Ok(sums)
        };
        out.push(one().map_err(|e| e.code));
    }
    out
}

/// A seek flushes and sends from a sync sample, which a container may mark on a frame that is
/// no keyframe: after the flush, what decodes from it is what a new decoder gives (libvpx's
/// references from before the seek are gone).
#[test]
fn flush_forgets_the_references() {
    for name in [
        "vp90-2-02-size-130x132.webm",
        "vp90-2-16-intra-only.webm",
        "vp90-2-20-big_superframe-01.webm",
    ] {
        let (track, pk) = packets(name);
        // Row multithreading too: the reset must not leave a worker's state behind.
        let four = DecodeThreads {
            threads: 4,
            frame_delay: 0,
        };
        for threads in [DecodeThreads::SINGLE, four] {
            for k in [1, pk.len() / 2] {
                let fresh = per_packet(open(&track, threads).as_mut(), &pk[k..]);
                let mut dec = open(&track, threads);
                decode_all(dec.as_mut(), &pk).unwrap();
                dec.flush().unwrap();
                let after = per_packet(dec.as_mut(), &pk[k..]);
                assert_eq!(
                    after, fresh,
                    "{name} from packet {k}, {} threads",
                    threads.threads
                );
            }
        }
    }
    // An inter frame with no keyframe before it does not decode.
    let (track, pk) = packets("vp90-2-02-size-130x132.webm");
    let mut dec = open(&track, DecodeThreads::SINGLE);
    decode_all(dec.as_mut(), &pk).unwrap();
    dec.flush().unwrap();
    assert_eq!(
        per_packet(dec.as_mut(), &pk[1..2]),
        [Err("DECODE_FAILED".to_string())]
    );
}

#[test]
fn threads_bit_exact_with_one() {
    for name in [
        "vp90-2-16-intra-only.webm",
        "vp90-2-20-big_superframe-02.webm",
        "vp92-2-20-10bit-yuv420.webm",
    ] {
        let (track, pk) = packets(name);
        let one: Vec<String> = decode_all(open(&track, DecodeThreads::SINGLE).as_mut(), &pk)
            .unwrap()
            .iter()
            .map(md5)
            .collect();
        for threads in [2, 4, 0] {
            let t = DecodeThreads {
                threads,
                frame_delay: 0,
            };
            let many: Vec<String> = decode_all(open(&track, t).as_mut(), &pk)
                .unwrap()
                .iter()
                .map(md5)
                .collect();
            assert_eq!(many, one, "{name} with {threads} threads");
        }
        assert_eq!(one, md5s(name), "{name}");
    }
}

#[test]
fn seek_through_frame_reader() {
    let name = "vp90-2-10-show-existing-frame.webm";
    let bytes = std::fs::read(dir().join(name)).unwrap();
    let mut r = FrameReader::open(Cursor::new(bytes), &Limits::default(), &caps()).unwrap();
    assert_eq!(r.backend().0, "libvpx");
    let want = md5s(name);
    let n = r.table().frames().len();
    assert_eq!(n, want.len());
    for i in [n - 1, 3, 0, n / 2, n / 2 + 1, 1, n - 2] {
        assert_eq!(md5(r.frame(i).unwrap()), want[i], "frame {i}");
    }
    // The registry opens libvpx for a VP9 track.
    let (_, track) = demux(name);
    assert_eq!(
        open_decoder(&DecoderConfig::new(&track), &caps())
            .unwrap()
            .backend()
            .0,
        "libvpx"
    );
}

/// A vector with hidden frames and superframes, re-muxed by the test into MP4 and into WebM,
/// decodes to the same sums in the same order through `FrameReader`.
#[test]
fn webm_and_mp4_remux_decode_in_frame_order() {
    let name = "vp90-2-20-big_superframe-01.webm";
    let (track, pk) = packets(name);
    let want = md5s(name);
    assert_eq!(pk.len(), want.len(), "one shown frame a packet");
    let size = track.coded;
    let keys: Vec<bool> = (0..pk.len())
        .map(|i| track.table.frames()[i].keyframe)
        .collect();

    let mut w = Mp4Writer::new(Cursor::new(Vec::new()), Mp4Options::default()).unwrap();
    let t = w
        .add_video(VideoTrackConfig {
            config: track.config.clone(),
            coded: size,
            timescale: 30,
            rotation: Rotation::R0,
            pixel_aspect: Rational::from_int(1),
            colour: track.colour,
            hdr: None,
        })
        .unwrap();
    for (i, p) in pk.iter().enumerate() {
        w.write(t, p, i as i64, i as i64, 1, keys[i]).unwrap();
    }
    let mp4 = w.finish().unwrap().into_inner();

    let blocks: Vec<Block> = pk
        .iter()
        .enumerate()
        .map(|(i, p)| Block::simple(1, i as i64 * 33, keys[i], p.clone()))
        .collect();
    let webm = webm_writer::write(
        &webm_writer::Options {
            cues: true,
            ..Default::default()
        },
        &[Track::video(
            1,
            "V_VP9",
            size.width as u64,
            size.height as u64,
        )],
        &blocks,
    );

    for (kind, file) in [("mp4", mp4), ("webm", webm)] {
        let mut r = FrameReader::open(Cursor::new(file), &Limits::default(), &caps()).unwrap();
        let v = r.info().video.clone().unwrap();
        assert_eq!((v.codec, v.coded), (VideoCodec::Vp9, size), "{kind}");
        let n = r.table().frames().len();
        assert_eq!(n, want.len(), "{kind}");
        let got: Vec<String> = (0..n).map(|i| md5(r.frame(i).unwrap())).collect();
        assert_eq!(got, want, "{kind}");
    }
}

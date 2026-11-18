//! libvpx VP9 decode on Linux (6B-2 plan Task 9): every committed libvpx test vector decodes
//! to libvpx's own `.md5` (profiles 0 and 2; profile 1 is refused `reason: chroma`), a cut frame
//! is `DECODE_FAILED`, more threads give the same pictures as one, `FrameReader` seeks, and a
//! vector re-muxed into MP4 and into WebM by the test decodes in exactly its frame order.
#![cfg(target_os = "linux")]

use std::io::Cursor;
use std::path::PathBuf;
use std::sync::Arc;

use fin_codecs::vpx::LibvpxBackend;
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
    let mut failed = None;
    for cut in [key.len() / 2, key.len() / 4, 3, 1] {
        dec.flush().unwrap();
        if let Err(e) = dec.send(&key[..cut], 0).and_then(|_| dec.receive()) {
            failed = Some(e);
            break;
        }
    }
    let e = failed.expect("a cut keyframe fails to decode");
    assert_eq!(e.code, "DECODE_FAILED", "{e:?}");
    assert_eq!(e.details["backend"], "libvpx");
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

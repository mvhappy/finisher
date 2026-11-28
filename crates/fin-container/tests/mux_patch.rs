//! Rewriting bytes the muxer already took (6E Task 35: an H.264 export's level is written into
//! its `avcC` record and its in-band SPSs once the stream is measured): `Mp4Writer::patch`
//! overwrites bytes of a written sample, flushed or pending, and `Mp4Writer::replace_config`
//! the record the `moov` is written with. A file patched afterwards is byte-equal to one written
//! with those bytes in the first place, the `moov` larger than its reserve included.

use std::io::Cursor;

use fin_container::{CodecConfig, Mp4Options, Mp4Writer, VideoTrackConfig};
use fin_core::Rational;
use fin_media::{ColourTags, Rotation, Size};

fn avc(level: u8) -> VideoTrackConfig {
    VideoTrackConfig {
        config: CodecConfig::Avc {
            avcc: vec![
                1, 100, 0, level, 0xff, 0xe1, 0, 4, 0x67, 100, 0, level, 1, 0, 1, 0x68,
            ],
        },
        coded: Size::new(320, 180),
        timescale: 30,
        rotation: Rotation::R0,
        pixel_aspect: Rational::from_int(1),
        colour: ColourTags::BT709,
        hdr: None,
    }
}

/// Sample `i`'s bytes, with `level` at byte 7 of every tenth.
fn data(i: u32, level: u8) -> Vec<u8> {
    let mut d: Vec<u8> = (0..(20 + i % 13)).map(|k| (i * 31 + k) as u8).collect();
    if i.is_multiple_of(10) {
        d[7] = level;
    }
    d
}

/// 90 samples at 30 a second: chunks of a second, so samples 0 to 59 are flushed before the
/// last is written and 60 to 89 are still pending.
fn file(reserve: u64, level: u8, patch_to: Option<u8>) -> Vec<u8> {
    let opts = Mp4Options {
        moov_reserve: reserve,
        ..Mp4Options::default()
    };
    let mut w = Mp4Writer::new(Cursor::new(Vec::new()), opts).unwrap();
    let v = w.add_video(avc(level)).unwrap();
    for i in 0..90u32 {
        let t = i64::from(i);
        w.write(v, &data(i, level), t, t, 1, i % 30 == 0).unwrap();
    }
    if let Some(to) = patch_to {
        for i in (0..90).step_by(10) {
            w.patch(v, i, 7, &[to]).unwrap();
        }
        w.replace_config(v, avc(to).config).unwrap();
    }
    w.finish().unwrap().into_inner()
}

#[test]
fn a_patched_file_is_byte_equal_to_one_written_so() {
    for reserve in [64 << 10, 0, 100] {
        let want = file(reserve, 41, None);
        let got = file(reserve, 40, Some(41));
        assert_eq!(got.len(), want.len(), "reserve {reserve}");
        assert!(got == want, "reserve {reserve}: the patched file differs");
        // And the patch changed exactly those bytes.
        let before = file(reserve, 40, None);
        let differ = (before.iter().zip(&got)).filter(|(a, b)| a != b).count();
        assert_eq!(
            differ,
            9 + 2,
            "nine samples, the record's level and its SPS's"
        );
    }
}

#[test]
fn a_patch_outside_a_written_sample_is_refused() {
    let mut w = Mp4Writer::new(Cursor::new(Vec::new()), Mp4Options::default()).unwrap();
    let v = w.add_video(avc(40)).unwrap();
    for i in 0..3u32 {
        let t = i64::from(i);
        w.write(v, &data(i, 40), t, t, 1, i == 0).unwrap();
    }
    let size = data(1, 40).len() as u32;
    assert!(w.patch(v, 1, size - 1, &[0]).is_ok());
    for (sample, at, n) in [(1, size, 1), (1, size - 1, 2), (3, 0, 1)] {
        let e = w.patch(v, sample, at, &vec![0; n]).unwrap_err();
        assert_eq!(e.code, "INVALID_RANGE", "{sample} {at} {n}: {e:?}");
    }
    let unknown = fin_container::TrackRef(5);
    assert!(w.patch(unknown, 0, 0, &[0]).is_err());
    assert!(w.replace_config(unknown, avc(41).config).is_err());
}

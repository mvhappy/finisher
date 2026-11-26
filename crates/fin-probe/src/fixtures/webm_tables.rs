//! A WebM whose block lists are long and whose bytes are few (#224): `n` one-byte VP8 keyframes
//! in `SimpleBlock`s of 7 bytes each, and `n` one-byte PCM frames laced 256 to a block, written
//! as they are made, so a probe's sample limit is tested on WebM without committing big media.

use std::io::{BufWriter, Write};
use std::path::Path;

/// The id's bytes (ids keep their length marker).
fn id_bytes(id: u32) -> Vec<u8> {
    let b = id.to_be_bytes();
    let skip = b.iter().take_while(|&&c| c == 0).count().min(3);
    b[skip..].to_vec()
}

/// `n` as the shortest EBML size.
fn size_bytes(n: u64) -> Vec<u8> {
    let len = (1..=8)
        .find(|&l| n < (1u64 << (7 * l)) - 1)
        .expect("a size");
    let v = n | (1u64 << (7 * len));
    v.to_be_bytes()[8 - len..].to_vec()
}

fn element(id: u32, body: &[u8]) -> Vec<u8> {
    [id_bytes(id), size_bytes(body.len() as u64), body.to_vec()].concat()
}

fn uint(id: u32, v: u64) -> Vec<u8> {
    let b = v.to_be_bytes();
    let skip = b.iter().take_while(|&&c| c == 0).count().min(7);
    element(id, &b[skip..])
}

/// Frames a laced audio block holds.
const LACE: u64 = 256;
/// Milliseconds a cluster spans: within a block's `i16` offset, a whole number of audio blocks.
const SPAN: u64 = 127 * LACE;

/// A WebM (1 ms ticks) of a VP8 video track of `n` one-byte keyframes, one a millisecond, and a
/// 48 kHz stereo PCM track of `n` one-byte frames, 256 to a fixed-laced block, one block every
/// 256 ms, in clusters of [`SPAN`] ms; the Segment's size is unknown.
pub fn write_webm_av(path: &Path, n: u32) {
    let n = u64::from(n);
    let mut f = BufWriter::new(std::fs::File::create(path).unwrap());
    let header = element(
        0x1A45_DFA3,
        &[
            uint(0x4286, 1),
            uint(0x42F7, 1),
            uint(0x42F2, 4),
            uint(0x42F3, 8),
            element(0x4282, b"webm"),
            uint(0x4287, 4),
            uint(0x4285, 2),
        ]
        .concat(),
    );
    f.write_all(&header).unwrap();
    f.write_all(&id_bytes(0x1853_8067)).unwrap();
    f.write_all(&[0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF])
        .unwrap();
    f.write_all(&element(0x1549_A966, &uint(0x2A_D7B1, 1_000_000)))
        .unwrap();
    let entry = |number: u64, kind: u64, codec: &[u8], media: Vec<u8>| {
        let body = [
            uint(0xD7, number),
            uint(0x73C5, number),
            uint(0x83, kind),
            element(0x86, codec),
            media,
        ];
        element(0xAE, &body.concat())
    };
    let video = element(0xE0, &[uint(0xB0, 320), uint(0xBA, 180)].concat());
    let rate = 48_000f64.to_be_bytes();
    let audio = element(0xE1, &[element(0xB5, &rate), uint(0x9F, 2)].concat());
    let tracks = [
        entry(1, 1, b"V_VP8", video),
        entry(2, 2, b"A_PCM/INT/LIT", audio),
    ];
    f.write_all(&element(0x1654_AE6B, &tracks.concat()))
        .unwrap();
    let audio_blocks = n.div_ceil(LACE);
    let mut start = 0;
    while start < n.max(audio_blocks * LACE) {
        let mut body = uint(0xE7, start);
        for ts in start..(start + SPAN).min(n) {
            // track 1, the offset, keyframe, one byte
            let rel = (ts - start) as u16;
            let b = [&[0x81], &rel.to_be_bytes()[..], &[0x80, 0]].concat();
            body.extend(element(0xA3, &b));
        }
        let first = start / LACE;
        for block in first..(first + SPAN / LACE).min(audio_blocks) {
            let frames = (n - block * LACE).min(LACE);
            let rel = (block * LACE - start) as u16;
            // track 2, the offset, keyframe and fixed lacing, frames less one, the frames
            let mut b = [&[0x82], &rel.to_be_bytes()[..], &[0x84, (frames - 1) as u8]].concat();
            b.resize(b.len() + frames as usize, 0);
            body.extend(element(0xA3, &b));
        }
        f.write_all(&element(0x1F43_B675, &body)).unwrap();
        start += SPAN;
    }
    f.flush().unwrap();
}

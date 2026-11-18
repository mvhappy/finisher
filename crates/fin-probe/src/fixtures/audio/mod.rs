//! Audio container writers for tests (feature `fixtures`): AIFF, CAF (`lpcm`, AAC packets),
//! FLAC (verbatim subframes), Ogg (Vorbis silence, Opus around given packets) and MP3 (silent
//! Layer III frames, with or without a Xing/LAME frame). A **`fin-codecs`-free copy** of
//! `fin-codecs`' `audio::testing` writers (6C plan Task 17: `fin-probe` must not link
//! `fin-codecs`), byte for byte (`tests/audio_containers.rs`'s
//! `fixture_writers_match_fin_codecs`). Each writer takes interleaved `f32` frames in `[-1, 1]`;
//! nothing is committed, every fixture is generated at test time.

pub mod aiff;
pub mod caf;
pub mod flac;
pub mod mp3;
pub mod ogg;

/// `x` as a `bits`-bit integer sample: `round(x × 2^(bits−1))`, clamped to the range.
pub fn to_int(x: f32, bits: u32) -> i32 {
    let scale = (1i64 << (bits - 1)) as f64;
    let q = (x as f64 * scale).round();
    q.clamp(-scale, scale - 1.0) as i32
}

/// Big-endian bytes of `x` as a `bits`-bit integer (16, 24 or 32).
pub(crate) fn int_be(x: f32, bits: u32, out: &mut Vec<u8>) {
    let v = to_int(x, bits).to_be_bytes();
    out.extend_from_slice(&v[4 - bits as usize / 8..]);
}

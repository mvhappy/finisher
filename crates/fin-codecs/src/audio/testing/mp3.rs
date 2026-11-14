//! Silent MPEG-1 Layer III frames (48 kHz, 128 kb/s, 1,152 samples each): a header, zeroed side
//! information (every granule's `part2_3_length` 0) and zeroed main data, which decode to
//! silence. Nothing in the tree encodes MP3, so tests that need real MPEG audio packets (MP3 in
//! MP4, the Xing frame count) build them here; real MP3 audio comes from the fixture cache.

/// Bytes in one frame: 144 × 128,000 / 48,000.
pub const FRAME_BYTES: usize = 384;
pub const FRAME_SAMPLES: u64 = 1152;

fn side_info(channels: u16) -> usize {
    if channels == 1 { 17 } else { 32 }
}

/// MPEG-1 Layer III bitrates (kb/s) by header index (ISO/IEC 11172-3 §2.4.2.3).
const KBPS: [u32; 15] = [
    0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
];

/// One silent frame, mono or stereo.
pub fn frame(channels: u16) -> Vec<u8> {
    frame_at(channels, 128)
}

/// One silent frame at `kbps` (one of the MPEG-1 Layer III bitrates), mono or stereo.
pub fn frame_at(channels: u16, kbps: u32) -> Vec<u8> {
    let index = KBPS[1..]
        .iter()
        .position(|&k| k == kbps)
        .expect("an MPEG-1 L3 bitrate")
        + 1;
    let mode = if channels == 1 { 0xC0 } else { 0x00 };
    let mut f = vec![0xFF, 0xFB, ((index as u8) << 4) | 0x04, mode];
    f.resize(144 * kbps as usize * 1000 / 48_000, 0);
    f
}

/// An untagged VBR MP3: `count` silent frames at `kbps` for each `(kbps, count)` run, in order.
pub fn vbr(channels: u16, runs: &[(u32, u32)]) -> Vec<u8> {
    let mut out = Vec::new();
    for &(kbps, count) in runs {
        for _ in 0..count {
            out.extend_from_slice(&frame_at(channels, kbps));
        }
    }
    out
}

/// A Xing tag frame declaring `frames` audio frames and `bytes` bytes (no LAME extension).
pub fn xing(channels: u16, frames: u32, bytes: u32) -> Vec<u8> {
    let mut f = frame(channels);
    let at = 4 + side_info(channels);
    f[at..at + 4].copy_from_slice(b"Xing");
    f[at + 4..at + 8].copy_from_slice(&3u32.to_be_bytes());
    f[at + 8..at + 12].copy_from_slice(&frames.to_be_bytes());
    f[at + 12..at + 16].copy_from_slice(&bytes.to_be_bytes());
    f
}

/// A Xing frame declaring `frames` frames with a LAME extension stating `delay` and `padding`.
pub fn xing_lame(channels: u16, frames: u32, delay: u32, padding: u32) -> Vec<u8> {
    let bytes = (frames as usize + 1) * FRAME_BYTES;
    let mut f = xing(channels, frames, bytes as u32);
    let at = 4 + side_info(channels) + 16;
    f[at..at + 4].copy_from_slice(b"LAME");
    // 12 bits each, stored as `delay − 529` and `padding + 529` (symphonia's decoding).
    let trim = ((delay - 529) << 12) | (padding + 529);
    f[at + 21..at + 24].copy_from_slice(&trim.to_be_bytes()[1..]);
    f
}

/// An ID3v2.3 tag of `body` zero bytes.
pub fn id3(body: u32) -> Vec<u8> {
    let size = (0..4).map(|i| ((body >> (21 - 7 * i)) & 0x7F) as u8);
    let mut t = b"ID3\x03\x00\x00".to_vec();
    t.extend(size);
    t.resize(10 + body as usize, 0);
    t
}

/// An MP3 file of `frames` silent frames, led by a Xing frame that states the count when `xing`.
pub fn mp3(channels: u16, frames: u32, xing_tag: bool) -> Vec<u8> {
    let mut out = Vec::new();
    if xing_tag {
        let bytes = (frames as usize + 1) * FRAME_BYTES;
        out.extend_from_slice(&xing(channels, frames, bytes as u32));
    }
    for _ in 0..frames {
        out.extend_from_slice(&frame(channels));
    }
    out
}

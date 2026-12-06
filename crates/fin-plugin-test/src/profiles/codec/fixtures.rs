//! The generated fixture set (media §13.5): frame-id pictures (`fin_media::frame_id`, spec
//! §13.3) in a session's frame format, raw fixtures for a backend's own encoder to encode, and
//! the truncated and corrupt variants of any encoded fixture. Nothing here is read from disk:
//! every byte is made from its arguments, the same on every platform.

use fin_media::frame_id::{pattern, read_id_y};
use fin_plugin_api::manifest::CodecChroma;
use fin_plugin_api::protocol::codec::{CodecStream, FrameFormat, FrameInfo, PacketInfo, TimeBase};

use super::{Fixture, Frame, Ids, Packet};

/// The seed of every generated picture.
pub const SEED: u64 = 0x8_4029;
/// A generated fixture's size: the frame-id code reads reliably through a lossy codec at it.
pub const WIDTH: u32 = 320;
pub const HEIGHT: u32 = 180;
/// Frames in a generated fixture.
pub const FRAMES: u32 = 12;
/// Its key frame interval.
pub const GOP: u32 = 4;

/// Picture `index` of a `width × height` fixture as tight 8-bit 4:2:0 (`yuv420p`).
pub fn picture(index: u32, width: u32, height: u32) -> Vec<u8> {
    let p = pattern(index, width, height, SEED);
    let mut out = p.y;
    out.extend_from_slice(&p.u);
    out.extend_from_slice(&p.v);
    out
}

/// The frame id `data` (one frame of `stream`) carries, read from its luma; `None` when it
/// does not read (a damaged or wrong picture) or the format has no luma plane.
pub fn frame_id(data: &[u8], stream: &CodecStream) -> Option<u32> {
    let (w, h) = (stream.width, stream.height);
    let luma = w as usize * h as usize;
    match stream.format {
        FrameFormat::Gray8 | FrameFormat::Yuv420p | FrameFormat::Nv12 => read_id_y(data, w, h),
        FrameFormat::Yuv420p10 => {
            let y: Vec<u8> = data
                .as_chunks::<2>()
                .0
                .iter()
                .take(luma)
                .map(|s| (u16::from_le_bytes(*s) >> 2).min(255) as u8)
                .collect();
            read_id_y(&y, w, h)
        }
        FrameFormat::Rgba8 => None,
    }
}

/// An 8-bit 4:2:0 stream of `codec` at the generated size (1/30 s ticks, `yuv420p` frames).
pub fn stream(codec: &str, profile: Option<String>) -> CodecStream {
    CodecStream {
        codec: codec.to_owned(),
        profile,
        bit_depth: 8,
        chroma: CodecChroma::Yuv420,
        width: WIDTH,
        height: HEIGHT,
        time_base: TimeBase { num: 1, den: 30 },
        format: FrameFormat::Yuv420p,
        extradata: 0,
    }
}

/// The raw frames of a generated fixture of `stream`: picture `i` at pts `i`, a key frame
/// every [`GOP`] (what an encoder is asked for).
pub fn raw_frames(stream: &CodecStream) -> Vec<Frame> {
    (0..FRAMES)
        .map(|i| {
            let data = picture(i, stream.width, stream.height);
            Frame {
                info: FrameInfo {
                    bytes: data.len() as u32,
                    pts: i64::from(i),
                    duration: 1,
                    keyframe: i.is_multiple_of(GOP),
                },
                data,
            }
        })
        .collect()
}

/// A fixture whose packets are the raw pictures themselves (a codec of the harness's own,
/// `raw`, for backends tested in process): packet `i` is picture `i`, a key frame every
/// [`GOP`].
pub fn raw_fixture(stream: &CodecStream) -> Fixture {
    let packets = raw_frames(stream)
        .into_iter()
        .map(|f| Packet {
            info: PacketInfo {
                bytes: f.info.bytes,
                pts: f.info.pts,
                dts: Some(f.info.pts),
                duration: 1,
                keyframe: f.info.keyframe,
                stream: 0,
            },
            data: f.data,
        })
        .collect();
    Fixture {
        name: format!("{}-{}x{}", stream.codec, stream.width, stream.height),
        stream: stream.clone(),
        extradata: Vec::new(),
        packets,
        ids: Ids::Pattern,
        reference: None,
    }
}

/// `fixture` cut short: a packet in the middle keeps its first third and the last packet its
/// first half (a file truncated mid-write, a damaged sample table).
pub fn truncated(fixture: &Fixture) -> Fixture {
    let mut out = variant(fixture, "truncated");
    let n = out.packets.len();
    if n == 0 {
        return out;
    }
    let mid = n / 2;
    for (i, keep) in [(mid, 3), (n - 1, 2)] {
        let p = &mut out.packets[i];
        p.data.truncate(p.data.len() / keep);
        p.info.bytes = p.data.len() as u32;
    }
    out
}

/// `fixture` with damaged packets: every packet after the first has a deterministic run of
/// its bytes (past its first eighth) overwritten, and the middle one is noise throughout.
pub fn corrupt(fixture: &Fixture) -> Fixture {
    let mut out = variant(fixture, "corrupt");
    let mut x = SEED;
    let mid = out.packets.len() / 2;
    for (i, p) in out.packets.iter_mut().enumerate().skip(1) {
        let from = if i == mid { 0 } else { p.data.len() / 8 };
        for (k, b) in p.data.iter_mut().enumerate().skip(from) {
            if i == mid || k.is_multiple_of(5) {
                x = next(x);
                *b ^= (x >> 24) as u8 | 1;
            }
        }
    }
    out
}

fn variant(fixture: &Fixture, what: &str) -> Fixture {
    Fixture {
        name: format!("{}/{what}", fixture.name),
        stream: fixture.stream.clone(),
        extradata: fixture.extradata.clone(),
        packets: fixture.packets.clone(),
        ids: fixture.ids,
        reference: None,
    }
}

/// A 64-bit LCG step (Knuth's MMIX constants).
fn next(x: u64) -> u64 {
    x.wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407)
}

/// BLAKE3 of a frame's bytes, hex: the T3 digest of fixtures the harness makes itself.
pub fn blake3_hex(data: &[u8]) -> String {
    blake3::hash(data).to_hex().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_carry_their_ids() {
        let s = stream("raw", None);
        for f in raw_frames(&s) {
            assert_eq!(frame_id(&f.data, &s), Some(f.info.pts as u32));
        }
    }

    #[test]
    fn variants_differ_from_the_fixture_and_keep_its_shape() {
        let f = raw_fixture(&stream("raw", None));
        let t = truncated(&f);
        let c = corrupt(&f);
        assert_eq!(t.packets.len(), f.packets.len());
        assert!(t.packets.last().unwrap().data.len() < f.packets.last().unwrap().data.len());
        assert_eq!(c.packets[0].data, f.packets[0].data);
        assert!(c.packets.iter().skip(1).all(|p| {
            let o = &f.packets[p.info.pts as usize];
            p.data.len() == o.data.len() && p.data != o.data
        }));
        assert_eq!(frame_id(&c.packets[6].data, &f.stream), None);
    }
}

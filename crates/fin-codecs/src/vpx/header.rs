//! What a VP9 packet's frame headers say before libvpx decodes it (VP9 bitstream spec §6.2,
//! Annex B): the frames of a superframe, and each frame's profile, kind, bit depth and size.
//! libvpx's own peek reads only the first frame of a packet and gives an intra-only frame's
//! size with `is_kf` 0, so the decoder reads every frame here to refuse a profile, bit depth or
//! size before libvpx allocates for it. Pure and bounded: a header it cannot read is left to
//! libvpx, whose frame-buffer limit (`shim/fin_vpx.c`) holds every allocation to `max_pixels`.

/// One frame's header, as far as the decoder checks it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FrameHeader {
    /// 0 to 3.
    pub profile: u8,
    /// 8, 10 or 12, for a keyframe or intra-only frame (an inter frame repeats its
    /// references'; `None`).
    pub bit_depth: Option<u8>,
    /// The frame size of a keyframe or intra-only frame (`None` for an inter frame, whose size
    /// may come from a reference, and for a shown existing frame).
    pub size: Option<(u32, u32)>,
}

/// The frames of a packet: a superframe's, by its index (Annex B), or the packet as one frame.
/// A size running past the packet ends the list there (libvpx refuses such an index).
pub(crate) fn frames(data: &[u8]) -> Vec<&[u8]> {
    let Some(&marker) = data.last() else {
        return Vec::new();
    };
    if marker & 0xe0 != 0xc0 {
        return vec![data];
    }
    let count = usize::from(marker & 7) + 1;
    let mag = usize::from((marker >> 3) & 3) + 1;
    let index = 2 + mag * count;
    if data.len() < index || data[data.len() - index] != marker {
        return vec![data];
    }
    let sizes = &data[data.len() - index + 1..data.len() - 1];
    let body = &data[..data.len() - index];
    let mut out = Vec::with_capacity(count);
    let mut at = 0usize;
    for s in sizes.chunks_exact(mag) {
        let size = s
            .iter()
            .rev()
            .fold(0usize, |n, &b| (n << 8) | usize::from(b));
        let Some(frame) = body.get(at..at.saturating_add(size)) else {
            break;
        };
        at += size;
        if !frame.is_empty() {
            out.push(frame);
        }
    }
    out
}

/// Bits read most significant first; `None` past the end.
struct Reader<'a> {
    data: &'a [u8],
    bit: usize,
}

impl Reader<'_> {
    fn f(&mut self, bits: u32) -> Option<u32> {
        let mut v = 0u32;
        for _ in 0..bits {
            let byte = *self.data.get(self.bit / 8)?;
            v = (v << 1) | u32::from((byte >> (7 - self.bit % 8)) & 1);
            self.bit += 1;
        }
        Some(v)
    }
}

const SYNC_CODE: u32 = 0x49_83_42;
const CS_RGB: u32 = 7;

/// A frame's header (§6.2 `uncompressed_header` up to `frame_size`), or `None` when it is not
/// one or ends first.
pub(crate) fn header(frame: &[u8]) -> Option<FrameHeader> {
    let mut r = Reader {
        data: frame,
        bit: 0,
    };
    if r.f(2)? != 2 {
        return None;
    }
    let low = r.f(1)? as u8;
    let profile = (r.f(1)? as u8) << 1 | low;
    if profile == 3 {
        r.f(1)?; // reserved_zero
    }
    let inter = FrameHeader {
        profile,
        bit_depth: None,
        size: None,
    };
    if r.f(1)? == 1 {
        return Some(inter); // show_existing_frame
    }
    let key = r.f(1)? == 0;
    let show = r.f(1)? == 1;
    let error_resilient = r.f(1)? == 1;
    let bit_depth = if key {
        sync_and_colour(&mut r, profile)?
    } else {
        let intra_only = !show && r.f(1)? == 1;
        if !error_resilient {
            r.f(2)?; // reset_frame_context
        }
        if !intra_only {
            return Some(inter);
        }
        if profile == 0 {
            (r.f(24)? == SYNC_CODE).then_some(8)?
        } else {
            sync_and_colour(&mut r, profile)?
        }
    };
    if !key {
        r.f(8)?; // refresh_frame_flags
    }
    let width = r.f(16)? + 1;
    let height = r.f(16)? + 1;
    Some(FrameHeader {
        profile,
        bit_depth: Some(bit_depth),
        size: Some((width, height)),
    })
}

/// `frame_sync_code` then `color_config` (§6.2.2): the bit depth.
fn sync_and_colour(r: &mut Reader<'_>, profile: u8) -> Option<u8> {
    if r.f(24)? != SYNC_CODE {
        return None;
    }
    let depth = if profile >= 2 {
        if r.f(1)? == 1 { 12 } else { 10 }
    } else {
        8
    };
    let odd = profile == 1 || profile == 3;
    if r.f(3)? != CS_RGB {
        r.f(1)?; // color_range
        if odd {
            r.f(3)?; // subsampling_x, subsampling_y, reserved_zero
        }
    } else if odd {
        r.f(1)?; // reserved_zero
    }
    Some(depth)
}

#[cfg(all(test, feature = "testing"))]
mod tests {
    use super::*;
    use crate::testing::vp9;

    #[test]
    fn reads_what_the_test_writer_wrote() {
        for profile in 0..4u8 {
            let depths: &[u8] = if profile >= 2 { &[10, 12] } else { &[8] };
            for &d in depths {
                let want = Some(FrameHeader {
                    profile,
                    bit_depth: Some(d),
                    size: Some((1920, 1080)),
                });
                assert_eq!(header(&vp9::keyframe(profile, d, 1920, 1080)), want);
                assert_eq!(header(&vp9::intra_only(profile, d, 1920, 1080)), want);
            }
        }
        assert_eq!(
            header(&vp9::keyframe(0, 8, 65536, 1)).unwrap().size,
            Some((65536, 1))
        );
    }

    #[test]
    fn inter_shown_existing_and_garbage() {
        // frame_marker 2, profile 0, show_existing_frame 1.
        let existing = header(&[0b1000_1000]).unwrap();
        assert_eq!((existing.bit_depth, existing.size), (None, None));
        // frame_type 1, show_frame 1, error_resilient 0, reset_frame_context 0: inter.
        let inter = header(&[0b1000_0110, 0]).unwrap();
        assert_eq!((inter.profile, inter.size), (0, None));
        assert_eq!(header(&[0b0100_0000]), None);
        assert_eq!(header(&[]), None);
        // A keyframe cut inside its sync code, or with a wrong one.
        let key = vp9::keyframe(0, 8, 64, 64);
        assert_eq!(header(&key[..2]), None);
        let mut bad = key.clone();
        bad[1] ^= 0x01;
        assert_eq!(header(&bad), None);
    }

    #[test]
    fn superframes_split_by_their_index() {
        let (a, b) = (vp9::keyframe(0, 8, 64, 64), vp9::intra_only(0, 8, 32, 32));
        let sf = vp9::superframe(&[&a, &b]);
        assert_eq!(frames(&sf), [a.as_slice(), b.as_slice()]);
        // No index, or a marker without its twin at the index's start: one frame.
        assert_eq!(frames(&a), [a.as_slice()]);
        let mut lone = a.clone();
        lone.push(0xc0);
        assert_eq!(frames(&lone), [lone.as_slice()]);
        // A size past the packet ends the list; an empty packet has none.
        let mut over = sf.clone();
        let n = over.len();
        over[n - 5..n - 1].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(frames(&over), [a.as_slice()]);
        assert!(frames(&[]).is_empty());
        // One-byte sizes (mag 1).
        let mut small = vec![0x82, 0x83, 0x84];
        small.extend_from_slice(&[0xc1, 1, 2, 0xc1]);
        assert_eq!(frames(&small), [&[0x82][..], &[0x83, 0x84][..]]);
    }
}

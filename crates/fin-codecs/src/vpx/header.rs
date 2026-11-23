//! What a VP9 packet's frame headers say before libvpx decodes it (VP9 bitstream spec §6.2,
//! Annex B): the frames of a superframe, and each frame's profile, bit depth, size and the
//! reference slots it refreshes. libvpx's own peek reads only the first frame of a packet, and
//! libvpx allocates its context state for a frame's size before it asks for a frame buffer, so
//! the decoder reads every frame here and holds its size to `max_pixels` before libvpx sees the
//! packet: a key or intra-only frame's size is in its header, an inter frame's is written out
//! or a reference's, which [`Refs`] knows from the frames before it. Pure and bounded.

/// What a packet holds, as libvpx's `vp9_parse_superframe_index` and `decoder_decode` take it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Packet<'a> {
    /// No superframe index: one frame. libvpx would decode a frame after its end too, so the
    /// decoder sends it with an index of its own ([`indexed`]).
    Frame(&'a [u8]),
    /// A superframe's frames, by its index (empty ones included).
    Superframe(Vec<&'a [u8]>),
    /// A marker without its index (libvpx's corrupt frame), or sizes past the frames: libvpx
    /// checks them against the whole packet, so a frame reaching into the index would decode
    /// unread.
    BadIndex,
}

/// The frames of a packet (Annex B).
pub(crate) fn packet(data: &[u8]) -> Packet<'_> {
    let Some(&marker) = data.last() else {
        return Packet::Frame(data);
    };
    if marker & 0xe0 != 0xc0 {
        return Packet::Frame(data);
    }
    let count = usize::from(marker & 7) + 1;
    let mag = usize::from((marker >> 3) & 3) + 1;
    let index = 2 + mag * count;
    if data.len() < index || data[data.len() - index] != marker {
        return Packet::BadIndex;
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
            return Packet::BadIndex;
        };
        at += size;
        out.push(frame);
    }
    Packet::Superframe(out)
}

/// `frame` as a superframe of itself: libvpx decodes just the one frame (its loop over a packet
/// without an index would go on to whatever follows the frame's end). `None` for a frame over
/// 4 GiB, which libvpx does not take.
pub(crate) fn indexed(frame: &[u8]) -> Option<Vec<u8>> {
    const MARKER: u8 = 0b1100_0000 | (3 << 3); // one frame, 4-byte size
    let size = u32::try_from(frame.len()).ok()?;
    let mut out = Vec::with_capacity(frame.len() + 6);
    out.extend_from_slice(frame);
    out.push(MARKER);
    out.extend_from_slice(&size.to_le_bytes());
    out.push(MARKER);
    Some(out)
}

/// Where a frame's size comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FrameSize {
    /// Written out (a key or intra-only frame, or an inter frame with no `found_ref`).
    Coded(u32, u32),
    /// The size of the frame in this reference slot (an inter frame's `found_ref`).
    Ref(usize),
    /// A shown existing frame: nothing decodes, no slot is refreshed.
    Existing,
}

/// One frame's header, as far as the decoder checks it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FrameHeader {
    /// 0 to 3.
    pub profile: u8,
    /// 8, 10 or 12, for a keyframe or intra-only frame (an inter frame repeats its
    /// references'; `None`).
    pub bit_depth: Option<u8>,
    pub size: FrameSize,
    /// The reference slots the frame refreshes (`refresh_frame_flags`; all for a keyframe).
    pub refresh: u8,
}

/// The size of the frame in each of the 8 reference slots, and the bit depth frames decode at,
/// as libvpx will have them: every slot empty and no depth in a new or reset decoder, the slots
/// filled by each frame's `refresh`, the depth set by each key or intra-only frame (an inter
/// frame decodes at the depth before it, whatever its profile bit says: libvpx does not read
/// it). Every size here was held to the limit before its frame reached libvpx, so a slot libvpx
/// filled otherwise (a packet that failed part way, its later frames' refreshes taken here)
/// holds a size within it too; after a failed packet libvpx decodes no inter frame until a key
/// or intra-only frame sets the depth again.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Refs {
    slots: [Option<(u32, u32)>; 8],
    depth: Option<u8>,
}

impl Refs {
    /// The size `h` decodes at; `None` for a shown existing frame, or a reference no frame has
    /// filled (libvpx refuses that frame).
    pub fn size(&self, h: &FrameHeader) -> Option<(u32, u32)> {
        match h.size {
            FrameSize::Coded(w, ht) => Some((w, ht)),
            FrameSize::Ref(slot) => self.slots[slot],
            FrameSize::Existing => None,
        }
    }

    /// The bit depth `h` decodes at: its own (a key or intra-only frame), or the last such
    /// frame's; `None` before any (libvpx refuses an inter frame then).
    pub fn depth(&self, h: &FrameHeader) -> Option<u8> {
        h.bit_depth.or(self.depth)
    }

    /// The state after `h`, of `size`, decodes.
    pub fn decoded(&mut self, h: &FrameHeader, size: (u32, u32)) {
        self.depth = self.depth(h);
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if h.refresh >> i & 1 == 1 {
                *slot = Some(size);
            }
        }
    }

    /// After a packet libvpx failed: it decodes no inter frame until a key or intra-only frame,
    /// which brings its own depth.
    pub fn failed(&mut self) {
        self.depth = None;
    }

    #[cfg(test)]
    pub fn set(&mut self, slot: usize, size: (u32, u32)) {
        self.slots[slot] = Some(size);
    }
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

    /// `frame_width_minus_1`, `frame_height_minus_1` (§6.2.5).
    fn size(&mut self) -> Option<FrameSize> {
        Some(FrameSize::Coded(self.f(16)? + 1, self.f(16)? + 1))
    }
}

const SYNC_CODE: u32 = 0x49_83_42;
const CS_RGB: u32 = 7;

/// A frame's header (§6.2 `uncompressed_header` up to its frame size, as libvpx's
/// `read_uncompressed_header` reads it), or `None` when it is not one or ends first: libvpx
/// fails such a frame before it reads a size.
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
    if r.f(1)? == 1 {
        r.f(3)?; // frame_to_show_map_idx
        return Some(FrameHeader {
            profile,
            bit_depth: None,
            size: FrameSize::Existing,
            refresh: 0,
        });
    }
    let key = r.f(1)? == 0;
    let show = r.f(1)? == 1;
    let error_resilient = r.f(1)? == 1;
    if key {
        let bit_depth = Some(sync_and_colour(&mut r, profile)?);
        let size = r.size()?;
        return Some(FrameHeader {
            profile,
            bit_depth,
            size,
            refresh: 0xff,
        });
    }
    let intra_only = !show && r.f(1)? == 1;
    if !error_resilient {
        r.f(2)?; // reset_frame_context
    }
    if intra_only {
        let bit_depth = if profile == 0 {
            (r.f(24)? == SYNC_CODE).then_some(8)?
        } else {
            sync_and_colour(&mut r, profile)?
        };
        let refresh = r.f(8)? as u8;
        let size = r.size()?;
        return Some(FrameHeader {
            profile,
            bit_depth: Some(bit_depth),
            size,
            refresh,
        });
    }
    let refresh = r.f(8)? as u8;
    let mut refs = [0usize; 3];
    for slot in &mut refs {
        *slot = r.f(3)? as usize; // ref_frame_idx
        r.f(1)?; // ref_frame_sign_bias
    }
    let mut size = None;
    for slot in refs {
        if r.f(1)? == 1 {
            size = Some(FrameSize::Ref(slot)); // found_ref
            break;
        }
    }
    let size = match size {
        Some(s) => s,
        None => r.size()?,
    };
    Some(FrameHeader {
        profile,
        bit_depth: None,
        size,
        refresh,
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
    use crate::testing::vp9::{self, InterSize};

    #[test]
    fn reads_what_the_test_writer_wrote() {
        for profile in 0..4u8 {
            let depths: &[u8] = if profile >= 2 { &[10, 12] } else { &[8] };
            for &d in depths {
                let want = |refresh| {
                    Some(FrameHeader {
                        profile,
                        bit_depth: Some(d),
                        size: FrameSize::Coded(1920, 1080),
                        refresh,
                    })
                };
                assert_eq!(header(&vp9::keyframe(profile, d, 1920, 1080)), want(0xff));
                assert_eq!(header(&vp9::intra_only(profile, d, 1920, 1080)), want(0xff));
            }
        }
        assert_eq!(
            header(&vp9::keyframe(0, 8, 65536, 1)).unwrap().size,
            FrameSize::Coded(65536, 1)
        );
    }

    #[test]
    fn inter_frames_name_their_size_or_a_reference() {
        let h = header(&vp9::inter(2, 0b100, [5, 6, 7], InterSize::Coded(640, 360))).unwrap();
        assert_eq!(
            h,
            FrameHeader {
                profile: 2,
                bit_depth: None,
                size: FrameSize::Coded(640, 360),
                refresh: 0b100,
            }
        );
        // `found_ref` on the k-th reference names that reference's slot.
        for (k, slot) in [(0, 5), (1, 6), (2, 7)] {
            let h = header(&vp9::inter(0, 1, [5, 6, 7], InterSize::Ref(k))).unwrap();
            assert_eq!((h.size, h.refresh), (FrameSize::Ref(slot), 1));
        }
        let e = header(&vp9::existing(0, 3)).unwrap();
        assert_eq!(
            (e.size, e.refresh, e.bit_depth),
            (FrameSize::Existing, 0, None)
        );
        // Cut before its size, or before `found_ref`: unread (libvpx fails it there too).
        let inter = vp9::inter(0, 1, [0, 0, 0], InterSize::Coded(64, 64));
        assert_eq!(header(&inter[..4]), None);
        assert_eq!(header(&inter[..2]), None);
        // Profile 3 (a reserved bit), show_existing_frame, then 2 of the 3 bits of the slot.
        assert_eq!(header(&[0b1011_0100]), None, "show_existing_frame cut");
    }

    #[test]
    fn refs_follow_refresh_flags() {
        let mut refs = Refs::default();
        let from = |slot| FrameHeader {
            profile: 0,
            bit_depth: None,
            size: FrameSize::Ref(slot),
            refresh: 0,
        };
        let refreshing = |refresh| FrameHeader { refresh, ..from(0) };
        assert_eq!(refs.size(&from(0)), None, "a new decoder has no reference");
        refs.decoded(&refreshing(0xff), (64, 48)); // a keyframe
        refs.decoded(&refreshing(0b0000_0110), (32, 16)); // an intra-only or inter frame
        refs.decoded(&refreshing(0), (8, 8)); // a frame refreshing none
        let sizes: Vec<_> = (0..8).map(|s| refs.size(&from(s))).collect();
        let mut want = vec![Some((64, 48)); 8];
        want[1] = Some((32, 16));
        want[2] = Some((32, 16));
        assert_eq!(sizes, want);
        let existing = FrameHeader {
            size: FrameSize::Existing,
            ..from(0)
        };
        assert_eq!(refs.size(&existing), None);
    }

    /// Key and intra-only frames set the depth; an inter frame takes it whatever its profile bit
    /// says (#418); a failed packet forgets it.
    #[test]
    fn the_depth_is_the_last_key_or_intra_only_frames() {
        let mut refs = Refs::default();
        let spoofed = header(&vp9::inter(2, 1, [0, 0, 0], InterSize::Coded(64, 64))).unwrap();
        assert_eq!(refs.depth(&spoofed), None, "no depth before a keyframe");
        let key8 = header(&vp9::keyframe(0, 8, 64, 64)).unwrap();
        refs.decoded(&key8, (64, 64));
        assert_eq!(refs.depth(&spoofed), Some(8));
        refs.decoded(&spoofed, (64, 64));
        assert_eq!(
            refs.depth(&spoofed),
            Some(8),
            "an inter frame keeps the depth"
        );
        let intra10 = header(&vp9::intra_only(2, 10, 64, 64)).unwrap();
        assert_eq!(refs.depth(&intra10), Some(10));
        refs.decoded(&intra10, (64, 64));
        let plain = header(&vp9::inter(0, 1, [0, 0, 0], InterSize::Ref(0))).unwrap();
        assert_eq!(refs.depth(&plain), Some(10));
        let intra8 = header(&vp9::intra_only(0, 8, 64, 64)).unwrap();
        refs.decoded(&intra8, (64, 64));
        assert_eq!(
            refs.depth(&plain),
            Some(8),
            "a profile 0 intra-only frame is 8-bit"
        );
        refs.failed();
        assert_eq!(refs.depth(&plain), None);
        assert_eq!(refs.size(&plain), Some((64, 64)), "the slots stay");
    }

    #[test]
    fn garbage_is_unread() {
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
        assert_eq!(
            packet(&sf),
            Packet::Superframe(vec![a.as_slice(), b.as_slice()])
        );
        // No index: one frame, and as a superframe of itself, that frame alone.
        assert_eq!(packet(&a), Packet::Frame(&a));
        let one = indexed(&a).unwrap();
        assert_eq!(packet(&one), Packet::Superframe(vec![a.as_slice()]));
        assert_eq!(one, vp9::superframe(&[&a]));
        // A marker without its twin at the index's start, or an index longer than the packet.
        let mut lone = a.clone();
        lone.push(0xc0);
        assert_eq!(packet(&lone), Packet::BadIndex);
        assert_eq!(packet(&[0xc1]), Packet::BadIndex);
        // A size past the packet, or reaching into the index.
        let n = sf.len();
        let mut over = sf.clone();
        over[n - 5..n - 1].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(packet(&over), Packet::BadIndex);
        let mut into = sf.clone();
        into[n - 5..n - 1].copy_from_slice(&(b.len() as u32 + 1).to_le_bytes());
        assert_eq!(packet(&into), Packet::BadIndex);
        // Sizes short of the body leave the rest unread (libvpx ignores it); an empty frame is
        // kept, for the header check to refuse.
        let mut short = sf.clone();
        short[n - 5..n - 1].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(packet(&short), Packet::Superframe(vec![a.as_slice(), &[]]));
        assert_eq!(packet(&[]), Packet::Frame(&[]));
        // One-byte sizes (mag 1).
        let mut small = vec![0x82, 0x83, 0x84];
        small.extend_from_slice(&[0xc1, 1, 2, 0xc1]);
        assert_eq!(
            packet(&small),
            Packet::Superframe(vec![&[0x82][..], &[0x83, 0x84][..]])
        );
    }
}

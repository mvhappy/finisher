//! Hand-made VP9 packets for hostile-input tests (feature `testing`, never shipped): a frame's
//! uncompressed header up to its size (VP9 bitstream spec §6.2), zero-padded, and a superframe
//! around frames (Annex B). The bytes after the header are not a valid frame, so a decoder that
//! gets past the header fails on them; what a test checks is what happens before that.

/// Bits written most significant first.
#[derive(Default)]
struct Bits {
    out: Vec<u8>,
    n: usize,
}

impl Bits {
    fn put(&mut self, value: u32, bits: u32) {
        for i in (0..bits).rev() {
            if self.n.is_multiple_of(8) {
                self.out.push(0);
            }
            if (value >> i) & 1 == 1 {
                *self.out.last_mut().expect("pushed") |= 0x80 >> (self.n % 8);
            }
            self.n += 1;
        }
    }

    fn done(mut self) -> Vec<u8> {
        // Room for the rest of the header to read as zeros.
        self.out.resize(self.out.len() + PADDING, 0);
        self.out
    }
}

/// The zero bytes after the header.
const PADDING: usize = 32;

fn start(b: &mut Bits, profile: u8) {
    b.put(2, 2); // frame_marker
    b.put(u32::from(profile & 1), 1); // profile_low_bit
    b.put(u32::from(profile >> 1), 1); // profile_high_bit
    if profile == 3 {
        b.put(0, 1); // reserved_zero
    }
    b.put(0, 1); // show_existing_frame
}

fn sync_and_colour(b: &mut Bits, profile: u8, bit_depth: u8) {
    b.put(0x49_83_42, 24); // frame_sync_code
    if profile >= 2 {
        b.put(u32::from(bit_depth == 12), 1); // ten_or_twelve_bit
    }
    b.put(2, 3); // color_space: BT.709
    b.put(0, 1); // color_range
    if profile == 1 || profile == 3 {
        b.put(0, 2); // subsampling_x, subsampling_y: 4:4:4
        b.put(0, 1); // reserved_zero
    }
}

fn size(b: &mut Bits, width: u32, height: u32) {
    b.put(width - 1, 16);
    b.put(height - 1, 16);
    b.put(0, 1); // render_and_frame_size_different
}

/// A shown keyframe's header: `profile` (0–3), `bit_depth` (10 or 12 for profiles 2 and 3),
/// `width` × `height` (1 to 65536 each).
pub fn keyframe(profile: u8, bit_depth: u8, width: u32, height: u32) -> Vec<u8> {
    let mut b = Bits::default();
    start(&mut b, profile);
    b.put(0, 1); // frame_type: key
    b.put(1, 1); // show_frame
    b.put(0, 1); // error_resilient_mode
    sync_and_colour(&mut b, profile, bit_depth);
    size(&mut b, width, height);
    b.done()
}

/// A hidden intra-only frame's header refreshing every reference slot (as [`keyframe`]; a
/// profile 0 intra-only frame signals no colour, which is 8-bit 4:2:0).
pub fn intra_only(profile: u8, bit_depth: u8, width: u32, height: u32) -> Vec<u8> {
    let mut b = Bits::default();
    start(&mut b, profile);
    b.put(1, 1); // frame_type: non-key
    b.put(0, 1); // show_frame
    b.put(0, 1); // error_resilient_mode
    b.put(1, 1); // intra_only
    b.put(0, 2); // reset_frame_context
    if profile == 0 {
        b.put(0x49_83_42, 24);
    } else {
        sync_and_colour(&mut b, profile, bit_depth);
    }
    b.put(0xff, 8); // refresh_frame_flags
    size(&mut b, width, height);
    b.done()
}

/// `frames` as one superframe: the frames, then the index (sizes in 4 bytes each) between two
/// marker bytes.
pub fn superframe(frames: &[&[u8]]) -> Vec<u8> {
    assert!(
        (1..=8).contains(&frames.len()),
        "a superframe holds 1 to 8 frames"
    );
    let marker = 0b1100_0000 | (3 << 3) | (frames.len() as u8 - 1);
    let mut out: Vec<u8> = frames.concat();
    out.push(marker);
    for f in frames {
        out.extend_from_slice(&(f.len() as u32).to_le_bytes());
    }
    out.push(marker);
    out
}

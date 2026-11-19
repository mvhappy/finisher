//! `av1w`: Finisher's restricted AV1 OBU writer (6B-2 Task 7; feature `testing`, never
//! shipped). It writes the structural streams the stateless AV1 machine's tests need and
//! SVT-AV1 never emits (show-existing key frames, tile groups split over OBUs, operating
//! points, other profiles, `update_grain` 0): low-overhead OBUs (AV1 5.3, with
//! `obu_has_size_field` set) holding a sequence header, frame headers, tile groups and frames.
//! Tiles carry the writer's bytes, not coded tile data.
//!
//! Every named header field's bit offset is recorded ([`bits::Offsets`]), from the start of the
//! OBU it is in, so the writer can become #18's AV1 encoder header writer (VA-API takes the
//! offsets of the quantizer, loop filter, CDEF and loop restoration fields and the header size
//! in bits).

pub mod bits;
pub mod frame;
pub mod gm;
pub mod seq;
pub mod tile_group;

pub use bits::{BitWriter, Offsets, Written, leb128, read_bits};
pub use frame::{FrameHeader, FrameKind, Grain, GrainParams, PRIMARY_REF_NONE, TileLayout};
pub use gm::GlobalMotion;
pub use seq::{OperatingPoint, SeqHeader};

/// `obu_type`s (AV1 6.2.2).
pub mod obu_type {
    pub const SEQUENCE_HEADER: u8 = 1;
    pub const TEMPORAL_DELIMITER: u8 = 2;
    pub const FRAME_HEADER: u8 = 3;
    pub const TILE_GROUP: u8 = 4;
    pub const FRAME: u8 = 6;
    pub const PADDING: u8 = 15;
}

/// An OBU extension header's layer ids.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Layer {
    pub temporal_id: u8,
    pub spatial_id: u8,
}

/// One OBU: header (with `obu_has_size_field` 1 and, with `layer`, the extension), `leb128`
/// size and `payload`; the payload's offsets move behind the header.
pub fn obu(kind: u8, layer: Option<Layer>, payload: &Written) -> Written {
    let mut w = BitWriter::new();
    w.put(0, 1); // obu_forbidden_bit
    w.field("obu_type", u64::from(kind), 4);
    w.bit(layer.is_some());
    w.put(1, 1); // obu_has_size_field
    w.put(0, 1); // obu_reserved_1bit
    if let Some(l) = layer {
        w.put(u64::from(l.temporal_id), 3);
        w.put(u64::from(l.spatial_id), 2);
        w.put(0, 3);
    }
    w.mark("obu_size");
    w.bytes(&leb128(payload.data.len() as u64));
    let at = w.position();
    let mut out = w.finish();
    out.offsets.extend(&payload.offsets, at);
    out.data.extend_from_slice(&payload.data);
    out
}

/// A temporal delimiter OBU (every temporal unit starts with one).
pub fn temporal_delimiter() -> Vec<u8> {
    obu(obu_type::TEMPORAL_DELIMITER, None, &Written::default()).data
}

/// A sequence header OBU.
pub fn sequence_header(seq: &SeqHeader) -> Written {
    obu(obu_type::SEQUENCE_HEADER, None, &seq.write())
}

/// A frame header OBU (`show_existing_frame`, or a header whose tiles follow in tile group
/// OBUs).
pub fn frame_header(seq: &SeqHeader, h: &FrameHeader, layer: Option<Layer>) -> Written {
    let mut w = BitWriter::new();
    h.write(seq, &mut w);
    w.trailing_bits();
    obu(obu_type::FRAME_HEADER, layer, &w.finish())
}

/// A tile group OBU with tiles `start..` of `h`'s frame.
pub fn tile_group(
    seq: &SeqHeader,
    h: &FrameHeader,
    layer: Option<Layer>,
    start: u32,
    tiles: &[Vec<u8>],
) -> Written {
    let payload = tile_group::write(&h.tiles(seq), start, tiles);
    obu(obu_type::TILE_GROUP, layer, &payload)
}

/// A frame OBU: `h` and every tile of its frame, one byte vector each.
pub fn frame(seq: &SeqHeader, h: &FrameHeader, layer: Option<Layer>, tiles: &[Vec<u8>]) -> Written {
    assert!(
        h.show_existing.is_none(),
        "a frame OBU never shows an existing frame"
    );
    let layout = h.tiles(seq);
    assert_eq!(
        tiles.len() as u32,
        layout.count(),
        "a frame OBU holds every tile"
    );
    let mut w = BitWriter::new();
    h.write(seq, &mut w);
    w.byte_alignment();
    tile_group::body(&mut w, &layout, 0, tiles);
    obu(obu_type::FRAME, layer, &w.finish())
}

/// `n` tiles of `len` bytes each, tile `i` filled with byte `seed + i`.
pub fn tiles(n: u32, len: usize, seed: u8) -> Vec<Vec<u8>> {
    (0..n)
        .map(|i| vec![seed.wrapping_add(i as u8); len])
        .collect()
}

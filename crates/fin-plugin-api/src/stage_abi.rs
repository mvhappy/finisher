//! Stage ABI 1's fixed part (arch D48, #315; plugins spec §10.4): the constants of the effect
//! header recorded there, its byte encoding and the seed function.
//!
//! Nothing here is served yet: the frozen prelude `stage_abi_1.wgsl`, `naga` validation, pins
//! and the compositor's public stages are 8H's, whose first test reflects the prelude's header
//! struct against [`encode_header`]. Offsets 36 (`progress: f32`) and 40 (`duration: f32`,
//! seconds) are reserved by name in the spec, provisional until 8H confirms them, so they have
//! no constant and no [`Header`] field: the encoder writes zero there, as in every reserved byte.

/// The `stageAbi` an entry names for this layout.
pub const STAGE_ABI: u32 = 1;

/// The header's size: binding 0 starts with it even when an entry has no parameters.
pub const HEADER_BYTES: usize = 64;

/// Where an entry's parameters start in binding 0 (`vec4f` slots in `ParamSpec` order).
pub const PARAMS_OFFSET: usize = HEADER_BYTES;

/// Byte offsets of the header's recorded members; bytes 36…63 are reserved and zero.
pub mod offset {
    /// `vec2f`: the pass's output, in texels.
    pub const OUT_SIZE: usize = 0;
    /// `vec2f`: the pass's input, in texels.
    pub const IN_SIZE: usize = 8;
    /// `vec2f`: timeline pixels to processed pixels.
    pub const AXIS_SCALE: usize = 16;
    /// `f32`: seconds since the item's start on its timeline.
    pub const ITEM_TIME: usize = 24;
    /// `u32`: the frame index on that timeline.
    pub const FRAME: usize = 28;
    /// `u32`: [`seed`](super::seed) of the effect (or transition) id.
    pub const SEED: usize = 32;
}

/// The header's recorded values for one pass.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Header {
    pub out_size: [f32; 2],
    pub in_size: [f32; 2],
    pub axis_scale: [f32; 2],
    pub item_time: f32,
    pub frame: u32,
    pub seed: u32,
}

/// The header's 64 bytes, little-endian, reserved bytes zero.
pub fn encode_header(h: &Header) -> [u8; HEADER_BYTES] {
    let mut out = [0u8; HEADER_BYTES];
    let mut put = |at: usize, bytes: [u8; 4]| out[at..at + 4].copy_from_slice(&bytes);
    for (at, v) in [
        (offset::OUT_SIZE, h.out_size),
        (offset::IN_SIZE, h.in_size),
        (offset::AXIS_SCALE, h.axis_scale),
    ] {
        put(at, v[0].to_le_bytes());
        put(at + 4, v[1].to_le_bytes());
    }
    put(offset::ITEM_TIME, h.item_time.to_le_bytes());
    put(offset::FRAME, h.frame.to_le_bytes());
    put(offset::SEED, h.seed.to_le_bytes());
    out
}

/// Domain separation for [`seed`]. Its version follows [`STAGE_ABI`] (`v1` is stage ABI 1):
/// any change to the seed function or its inputs is `stageAbi: 2`, and this string moves with
/// it.
const SEED_DOMAIN: &[u8] = b"fin.stage.seed.v1\0";

/// An effect's seed from its effect id (a transition's from its transition id): the first 4
/// little-endian bytes of BLAKE3 over `"fin.stage.seed.v1\0"` and the id. The item id is not an
/// input because `item.split` gives the right half a new item id and keeps effect ids, so both
/// halves get one seed (their renders still differ where `itemTime` restarts). A generator's
/// seed is its stored `seed`, not this. Part of stage ABI 1: any change to this function or its
/// inputs is `stageAbi: 2`, with the domain string's version moving to match.
pub fn seed(id: &str) -> u32 {
    let mut h = blake3::Hasher::new();
    h.update(SEED_DOMAIN);
    h.update(id.as_bytes());
    let b = h.finalize();
    let b = b.as_bytes();
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

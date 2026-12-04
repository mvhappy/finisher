//! The header of binding 0 (pl §10.4; judge rulings 1 and 9): its offsets, the values one pass
//! gets, and their 64 little-endian bytes. `prelude_header_matches_encode_header` reflects the
//! prelude's `StageHeader` through `naga` against [`offset`] and [`encode_header`].

/// The header's size: binding 0 starts with it even when an entry has no parameters.
pub const HEADER_BYTES: usize = 64;

/// Where an entry's parameters start in binding 0 (`vec4f` slots in `ParamSpec` order).
pub const PARAMS_OFFSET: usize = HEADER_BYTES;

/// Byte offsets of the header's members; bytes 48…63 are reserved and zero.
pub mod offset {
    /// `vec2f`: the pass's output, in texels.
    pub const OUT_SIZE: usize = 0;
    /// `vec2f`: the pass's input, in texels.
    pub const IN_SIZE: usize = 8;
    /// `vec2f`: timeline pixels to the pass's texels.
    pub const AXIS_SCALE: usize = 16;
    /// `f32`: seconds since the item's start on its timeline (a transition's window's start).
    pub const ITEM_TIME: usize = 24;
    /// `u32`: the frame index on that timeline.
    pub const FRAME: usize = 28;
    /// `u32`: [`seed`](super::super::seed) of the effect (or transition) id; a generator's
    /// stored seed.
    pub const SEED: usize = 32;
    /// `f32`: over the edit span, `local / duration` (a transition's through its curve; ruling 1).
    pub const PROGRESS: usize = 36;
    /// `f32`: the item's edited duration, or the transition window's, in seconds (ruling 1).
    pub const DURATION: usize = 40;
    /// `f32`: content time (ruling 9): a clip's `sourceIn + local × speed`; a graphic's, nested
    /// item's or generator's `sourceIn + local`; an image's, adjustment's, caption's and a
    /// transition's equals `itemTime`.
    pub const SOURCE_TIME: usize = 44;
    /// The first reserved byte; 48…63 stay zero in stage ABI 1.
    pub const RESERVED: usize = 48;
}

/// The header's values for one pass.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Header {
    pub out_size: [f32; 2],
    pub in_size: [f32; 2],
    pub axis_scale: [f32; 2],
    pub item_time: f32,
    pub frame: u32,
    pub seed: u32,
    pub progress: f32,
    pub duration: f32,
    pub source_time: f32,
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
    put(offset::PROGRESS, h.progress.to_le_bytes());
    put(offset::DURATION, h.duration.to_le_bytes());
    put(offset::SOURCE_TIME, h.source_time.to_le_bytes());
    out
}

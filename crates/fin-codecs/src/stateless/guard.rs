//! Limits and framing checks before any parser call (6B-2 Global Constraints: untrusted
//! bitstreams; revision 4).

use fin_core::CoreError;

use super::Codec;

/// What a packet may be before a parser sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The most bytes of one packet (a VP9 chunk, an AV1 temporal unit).
    pub max_unit_bytes: usize,
    /// The most OBUs in one AV1 temporal unit.
    pub max_obus: usize,
    /// Pictures of more pixels are `DECODE_FAILED {reason: size}` before any allocation.
    pub max_pixels: u32,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            max_unit_bytes: 32 << 20,
            max_obus: 1024,
            max_pixels: crate::av1::MAX_PIXELS,
        }
    }
}

/// Checks `data`'s framing for `codec` (not built yet).
pub fn check_unit(_codec: Codec, _data: &[u8], _limits: &Limits) -> Result<(), CoreError> {
    Ok(())
}

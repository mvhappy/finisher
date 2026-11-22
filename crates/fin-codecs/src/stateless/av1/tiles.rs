//! Tile groups of the picture being decoded (AV1 5.11.1, 7.4): each group starts at the tile
//! after the last one submitted and stays inside the frame, so the backend gets every tile
//! once, in order; the picture ends with its last tile.

use cros_codecs::codec::av1::parser::{FrameHeaderObu, TileGroupObu};
use fin_core::CoreError;
use serde_json::json;

use super::super::guard::corrupt;

#[derive(Debug, Clone, Copy)]
pub(super) struct TileCursor {
    next: u32,
    total: u32,
}

impl TileCursor {
    pub fn new(h: &FrameHeaderObu) -> TileCursor {
        TileCursor {
            next: 0,
            total: h.tile_info.tile_cols * h.tile_info.tile_rows,
        }
    }

    /// Checks that `tg` continues the picture; `true` when it holds its last tile.
    pub fn accept(&mut self, tg: &TileGroupObu<'_>) -> Result<bool, CoreError> {
        let (start, end) = (tg.tg_start, tg.tg_end);
        let count = (end + 1).saturating_sub(start) as usize;
        if start != self.next || end < start || end >= self.total || tg.tiles.len() != count {
            let mut e = corrupt("tileOrder");
            e.details["tiles"] = json!({
                "start": start, "end": end, "expected": self.next, "total": self.total,
            });
            return Err(e);
        }
        self.next = end + 1;
        Ok(self.next == self.total)
    }
}

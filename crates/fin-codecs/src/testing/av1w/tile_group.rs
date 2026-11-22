//! `tile_group_obu()` (AV1 5.11.1): the tile range when the frame has more than one tile, then
//! each tile's size (`le(TileSizeBytes)`, minus one, all but the last) and its bytes. The bytes
//! are the writer's: no tile is entropy coded, which is all a stateless decoder's parser and
//! state machine look at.

use super::bits::{BitWriter, Written};
use super::frame::TileLayout;

/// Tiles `start..=end` of a frame with `layout`, one byte vector each.
pub fn write(layout: &TileLayout, start: u32, tiles: &[Vec<u8>]) -> Written {
    let mut w = BitWriter::new();
    body(&mut w, layout, start, tiles);
    w.finish()
}

/// Appends the tile group to `w` (a frame OBU's, after its header's `byte_alignment()`).
pub fn body(w: &mut BitWriter, layout: &TileLayout, start: u32, tiles: &[Vec<u8>]) {
    assert!(!tiles.is_empty(), "a tile group holds at least one tile");
    let end = start + tiles.len() as u32 - 1;
    assert!(
        end < layout.count(),
        "tiles {start}..={end} past the frame's"
    );
    if layout.count() > 1 {
        let whole = start == 0 && end == layout.count() - 1;
        w.field("tile_start_and_end_present_flag", u64::from(!whole), 1);
        if !whole {
            w.field("tg_start", u64::from(start), layout.bits());
            w.field("tg_end", u64::from(end), layout.bits());
        }
    }
    w.byte_alignment();
    let bytes = usize::from(layout.size_bytes);
    for (i, t) in tiles.iter().enumerate() {
        assert!(!t.is_empty(), "a tile has at least one byte");
        if i + 1 < tiles.len() {
            w.le(t.len() as u64 - 1, bytes);
        }
        w.mark("tile_data");
        w.bytes(t);
    }
}

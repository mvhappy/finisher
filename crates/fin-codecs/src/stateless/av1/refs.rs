//! The eight-slot reference map (AV1 7.20): each slot holds a surface (held once in the pool
//! per slot) and the size of the picture in it.

use super::super::{Cx, REF_SLOTS, SurfaceId};

#[derive(Debug, Default)]
pub(super) struct RefMap {
    slots: [Option<(SurfaceId, (u32, u32))>; REF_SLOTS],
}

impl RefMap {
    pub fn get(&self, slot: usize) -> Option<SurfaceId> {
        self.slots[slot].map(|(s, _)| s)
    }

    pub fn surfaces(&self) -> [Option<SurfaceId>; REF_SLOTS] {
        self.slots.map(|s| s.map(|(id, _)| id))
    }

    /// Each slot's picture size, `(0, 0)` when empty.
    pub fn sizes(&self) -> [(u32, u32); REF_SLOTS] {
        self.slots.map(|s| s.map_or((0, 0), |(_, size)| size))
    }

    pub fn size(&self, slot: usize) -> Option<(u32, u32)> {
        self.slots[slot].map(|(_, size)| size)
    }

    /// `refresh_frame_flags`: each set bit's slot takes `s` (of `size`), its old surface
    /// released.
    pub fn refresh(&mut self, cx: &mut Cx<'_>, flags: u32, s: SurfaceId, size: (u32, u32)) {
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if flags >> i & 1 == 1 {
                cx.retain(s);
                if let Some((old, _)) = slot.replace((s, size)) {
                    cx.release(old);
                }
            }
        }
    }

    /// Empties the slots of `flags` (a frame that failed before its reference update).
    pub fn clear_slots(&mut self, cx: &mut Cx<'_>, flags: u32) {
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if flags >> i & 1 == 1
                && let Some((old, _)) = slot.take()
            {
                cx.release(old);
            }
        }
    }

    /// Empties every slot (a new coded video sequence).
    pub fn clear(&mut self, cx: &mut Cx<'_>) {
        for slot in &mut self.slots {
            if let Some((old, _)) = slot.take() {
                cx.release(old);
            }
        }
    }
}

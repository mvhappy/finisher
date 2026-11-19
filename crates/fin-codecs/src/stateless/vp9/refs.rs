//! The eight VP9 reference slots (VP9 spec §8.10, the reference update process) and what the
//! motion-vector prediction keeps of the previous decoded frame (`use_prev_frame_mvs`).
//!
//! `update` is ported from `cros-codecs` 0.0.6 `src/decoder/stateless/vp9.rs`
//! (`update_references`; Copyright 2022 The ChromiumOS Authors, BSD-3-Clause, see
//! `THIRD_PARTY_NOTICES.md`), with each slot holding a surface reference in the pool.

use super::super::{Cx, REF_SLOTS, SurfaceId};

/// A decoded picture in a slot, at its own coded size (the pool's surfaces can be larger).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Slot {
    pub surface: SurfaceId,
    pub size: (u32, u32),
}

/// The reference slots; each filled slot holds its surface once in the pool.
#[derive(Debug, Default)]
pub(super) struct Refs {
    slots: [Option<Slot>; REF_SLOTS],
}

impl Refs {
    pub fn get(&self, i: usize) -> Option<Slot> {
        self.slots.get(i).copied().flatten()
    }

    /// The surfaces, for `PictureDesc::Vp9 { refs }`.
    pub fn surfaces(&self) -> [Option<SurfaceId>; REF_SLOTS] {
        self.slots.map(|s| s.map(|s| s.surface))
    }

    /// Each slot's coded size, `(0, 0)` when empty (`PictureDesc::Vp9 { ref_sizes }`).
    pub fn sizes(&self) -> [(u32, u32); REF_SLOTS] {
        self.slots.map(|s| s.map_or((0, 0), |s| s.size))
    }

    /// Empties the slots of `mask`, releasing their holds.
    pub fn clear(&mut self, mask: u8, cx: &mut Cx<'_>) {
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if mask & (1 << i) != 0
                && let Some(old) = slot.take()
            {
                cx.release(old.surface);
            }
        }
    }

    /// Puts `pic` in every slot of `refresh_frame_flags`, one hold per slot.
    pub fn update(&mut self, refresh_frame_flags: u8, pic: Slot, cx: &mut Cx<'_>) {
        self.clear(refresh_frame_flags, cx);
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if refresh_frame_flags & (1 << i) != 0 {
                cx.retain(pic.surface);
                *slot = Some(pic);
            }
        }
    }
}

/// What `use_prev_frame_mvs` needs of the previous **decoded** frame (revision 5, bench-proven:
/// a show-existing frame is not one; counting it breaks `vp90-2-10-show-existing-frame`). Its
/// surface, where a hardware decoder keeps the frame's motion vectors, is held once in the pool
/// until the next picture has begun (FFmpeg's `REF_FRAME_MVPAIR`), so the next frame never
/// decodes into it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Last {
    pub surface: SurfaceId,
    pub size: (u32, u32),
    pub shown: bool,
    pub intra_only: bool,
}

/// libvpx's rule (`vp9_decodeframe.c`): the previous decoded frame had this frame's size, was
/// shown and was not intra-only, and this frame is not error-resilient.
pub(super) fn use_prev_frame_mvs(
    last: Option<Last>,
    size: (u32, u32),
    error_resilient: bool,
) -> bool {
    last.is_some_and(|l| !error_resilient && l.size == size && l.shown && !l.intra_only)
}

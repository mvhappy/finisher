//! Nested groups (spec §5.1 step 1, 6D Decision 11): the one definition both compositors take a
//! nested item from.
//!
//! - **The target.** A nested item's children are drawn by the same walk into a transparent
//!   group accumulation of [`target_size`]: `⌈nested resolution × k⌉` per axis, `k` the
//!   output's scale (`out.width / frame.width` of the top-level plan, the same at every depth),
//!   so a nested 1080p timeline in a 1080p frame drawn at 540p is drawn at 540p, not 1080p.
//!   Each axis is at least 1; a target past [`MAX_SIDE`] on an axis is scaled down, its aspect
//!   kept, so its longer side is `MAX_SIDE`.
//! - **The picture.** The group is then a premultiplied picture of that size whose display size
//!   is the nested resolution, placed like any layer: its `fit`, transform, crop, effects, mask,
//!   opacity and blend apply to the composite as a whole (an internal input of the layer pass,
//!   never a [`crate::Picture`] a provider returns).
//! - **Inside.** The children are the nested timeline's layers: the frame is the nested
//!   resolution and the output the target, so their placements, adjustment layers (which adjust
//!   only the group's layers below them) and transitions (scheduled per group) are the group's.
//! - **Depth.** Groups nest through an explicit stack, never Rust recursion, as deep as eval's
//!   [`MAX_NESTING`] timelines (the root counted); a group deeper than that is not drawn and is
//!   skipped `NESTED_CYCLE {timeline, maxDepth}`, as eval refuses it. Each level holds its own
//!   accumulation (a GPU ping-pong pair from the texture pool, returned once the group is
//!   drawn), so a frame holds at most `MAX_NESTING` of them at once, however many groups it
//!   has.
//! - **Memory** ([`Budget`]). Each group accumulation costs [`BYTES_PER_TEXEL`] (16) bytes a
//!   texel in both compositors: a GPU `rgba16float` ping-pong pair, or the reference's one
//!   `f32` RGBA buffer; a group with a transition inside holds two (the upper side's). The walk
//!   charges a frame's group accumulations against [`GROUP_BUDGET`] (1 GiB) before anything is
//!   allocated: those open, and those the texture pool keeps once a group is drawn (a later
//!   group of a size freed earlier in the frame reuses one and is not charged again). A group
//!   that would pass it is not drawn, its children not walked: `MEDIA_LIMIT {limit:
//!   groupMemory, timeline, bytes, budget}`. The decision depends on the plan alone, so both
//!   compositors make it the same way. 1 GiB holds eight open full-frame groups at 4K output
//!   (133 MB each), one with a transition inside at 8K (1.06 GB), 32 at 1080p; eval's deepest
//!   chain (15 groups) of full frames fits up to about 2.8K output (2816 × 1584); 15 open 8192² groups
//!   (15 GiB on each side, the review's case) are refused from the second. This is the cheap
//!   early refusal; the real bound on everything the compositor allocates (groups, levels,
//!   stage passes, scratch, uploads, and what its pool keeps between frames) is
//!   [`crate::memory`].
//! - **Limitation.** `k` is the output's horizontal scale: an output squeezed horizontally more
//!   than vertically (a non-uniform output size) draws the group with fewer rows than the
//!   output shows it at, so it is vertically undersampled (the layer pass magnifies it); a
//!   group whose own transform scales it up is likewise drawn at `k`, not at its on-screen
//!   size. Products render at the timeline's aspect, where the two scales agree.

use std::collections::BTreeMap;

use fin_core::Resolution;
use fin_core::eval::MAX_NESTING;
use fin_media::Size;

#[cfg(not(target_os = "wasi"))]
pub(crate) mod gpu;

/// The longest side of a group target.
pub const MAX_SIDE: u32 = 8192;

/// The size a nested timeline of `nested` resolution is drawn at in a top-level plan of
/// `frame` resolution rendered at `out` (see the module docs). Exact integer arithmetic.
pub fn target_size(nested: Resolution, frame: Resolution, out: Size) -> Size {
    let (nw, nh) = (
        u64::from(nested.width.max(1)),
        u64::from(nested.height.max(1)),
    );
    let (num, den) = (u64::from(out.width), u64::from(frame.width.max(1)));
    let side = |n: u64| (n * num).div_ceil(den).max(1);
    let (w, h) = (side(nw), side(nh));
    let max = u64::from(MAX_SIDE);
    if w <= max && h <= max {
        return Size::new(w as u32, h as u32);
    }
    // `k` lowered to `MAX_SIDE / max(nw, nh)`: the longer side is exactly `MAX_SIDE`.
    let longer = nw.max(nh);
    let clamped = |n: u64| (n * max).div_ceil(longer).clamp(1, max) as u32;
    Size::new(clamped(nw), clamped(nh))
}

/// The deepest timeline a group may draw (the root counted).
pub(crate) const MAX_DEPTH: usize = MAX_NESTING;

/// A group as the compositors draw it: its target's size, the size its base box is fitted
/// from (the nested resolution) and its children's frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Group {
    pub size: Size,
    pub display: Size,
    pub frame: Resolution,
}

impl Group {
    /// The group of a nested timeline of `nested` resolution in a top-level plan of `frame`
    /// resolution rendered at `out`.
    pub(crate) fn new(nested: Resolution, frame: Resolution, out: Size) -> Group {
        Group {
            size: target_size(nested, frame, out),
            display: Size::new(nested.width.max(1), nested.height.max(1)),
            frame: nested,
        }
    }

    /// A track matte's composite (arch D47): an accumulation of the current one's frame and
    /// size, opened and closed as a group is.
    #[cfg(not(target_os = "wasi"))]
    pub(crate) fn matte(frame: Resolution, out: Size) -> Group {
        Group {
            size: out,
            display: out,
            frame,
        }
    }
}

/// Bytes a group accumulation costs a texel, in both compositors: a GPU `rgba16float`
/// ping-pong pair (2 × 8), or the reference's `f32` RGBA buffer (16).
pub const BYTES_PER_TEXEL: u64 = 16;

/// The most a frame's group accumulations may hold (see the module docs).
pub const GROUP_BUDGET: u64 = 1 << 30;

/// The accounting of a frame's group accumulations against [`GROUP_BUDGET`]: the bytes made
/// so far (open, or kept for reuse) and the free ones by size, as the GPU's texture pool keeps
/// them. One definition: the walk asks it, so both compositors refuse the same groups.
#[derive(Debug, Clone, Default)]
pub struct Budget {
    used: u64,
    free: BTreeMap<(u32, u32), u32>,
}

impl Budget {
    /// What `n` accumulations of `size` cost.
    pub fn bytes(size: Size, n: u32) -> u64 {
        u64::from(size.width) * u64::from(size.height) * BYTES_PER_TEXEL * u64::from(n)
    }

    /// Takes `n` accumulations of `size`: free ones first, the rest made and charged. When the
    /// charge would pass [`GROUP_BUDGET`] nothing is taken and the bytes the frame would then
    /// hold are the error.
    pub fn take(&mut self, size: Size, n: u32) -> Result<(), u64> {
        let key = (size.width, size.height);
        let reused = self.free.get(&key).copied().unwrap_or(0).min(n);
        let total = self.used + Budget::bytes(size, n - reused);
        if total > GROUP_BUDGET {
            return Err(total);
        }
        if reused > 0 {
            *self.free.entry(key).or_default() -= reused;
        }
        self.used = total;
        Ok(())
    }

    /// Gives back `n` accumulations of `size` (kept for reuse: still counted).
    pub fn give(&mut self, size: Size, n: u32) {
        *self.free.entry((size.width, size.height)).or_default() += n;
    }

    /// The bytes the frame's group accumulations hold.
    pub fn used(&self) -> u64 {
        self.used
    }
}

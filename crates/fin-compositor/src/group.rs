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
}

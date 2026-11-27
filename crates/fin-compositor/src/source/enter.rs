//! The walk's groups and provider context (6D Decision 11): entering a nested group (its
//! checks, its budget and memory charges, its chain), and the guard that keeps the provider in
//! the root's frame on every exit.

use fin_core::Resolution;
use fin_core::eval::{FramePlan, Layer};
use fin_media::{Rotation, Size};
use serde_json::json;

use super::{At, Level, Opened, State, context, part_skipped, skipped};
use crate::group::{GROUP_BUDGET, Group, MAX_DEPTH};
use crate::memory::{draw_bytes, input_bytes, pair_bytes};
use crate::picture::PictureProvider;
use crate::placement::never_placed;
use crate::stages::{Resources, StageChain};

/// The provider, told each level's frame and size, and back in the root's on every exit
/// (an error or a panic inside a group included): its drop re-nests it when it is away. If the
/// provider's `nest` itself panics while a panic unwinds, the process aborts (Rust's rule
/// for a panic during unwinding).
pub(super) struct Nesting<'s> {
    pub(super) src: &'s mut dyn PictureProvider,
    pub(super) root: (Resolution, Size),
    pub(super) away: bool,
}

impl Nesting<'_> {
    pub(super) fn nest(&mut self, frame: Resolution, out: Size) {
        self.away = (frame, out) != self.root;
        self.src.nest(frame, out);
    }
}

impl Drop for Nesting<'_> {
    fn drop(&mut self) {
        if self.away {
            self.away = false;
            let (frame, out) = self.root;
            self.src.nest(frame, out);
        }
    }
}

/// The level of group `l` met `at` (in a top-level plan `plan` drawn at `out`; `side` its
/// transition side and where its skips start, settled at its pop), or `None` when
/// it is not walked: it lands nowhere, or it is skipped (no children; too deep; past the
/// frame's group [`Budget`] or memory [`Ledger`], both checked before anything is allocated).
pub(super) fn enter<'a>(
    l: &'a Layer,
    at: At,
    plan: &FramePlan,
    out: Size,
    side: (bool, usize),
    st: &mut State<'_>,
) -> Option<Level<'a>> {
    let (Some(nested), Some(children)) = (&l.nested, &l.children) else {
        st.skips.push(skipped(
            l,
            "LAYER_UNAVAILABLE",
            json!({ "reason": "noSource" }),
        ));
        return None;
    };
    if never_placed(l) {
        return None;
    }
    if at.depth >= MAX_DEPTH {
        st.skips.push(skipped(
            l,
            "NESTED_CYCLE",
            json!({ "timeline": nested.timeline, "maxDepth": MAX_DEPTH }),
        ));
        return None;
    }
    let group = Group::new(nested.resolution, plan.resolution, out);
    let drawing = at.drawing && at.step.onto.is_some();
    st.mattes.instances += 1;
    let mut next = Level::new(
        children,
        group.frame,
        group.size,
        drawing,
        st.mattes.instances,
    );
    // Its own accumulation, and the upper side's when a transition opens inside it.
    let charged = if drawing {
        1 + u32::from(next.steps.iter().any(|s| s.open))
    } else {
        0
    };
    if let Err(bytes) = st.budget.take(group.size, charged) {
        st.skips.push(skipped(
            l,
            "MEDIA_LIMIT",
            json!({
                "limit": "groupMemory",
                "timeline": nested.timeline,
                "bytes": bytes,
                "budget": GROUP_BUDGET,
            }),
        ));
        return None;
    }
    let mut res = Resources::fetch(l, &mut *st.nesting.src);
    super::mattes::fill(l, &at, &st.mattes, &mut res);
    let Some(context) = context(
        l,
        group.size,
        group.display,
        Rotation::R0,
        None,
        at.frame,
        at.out,
    ) else {
        st.budget.give(group.size, charged);
        return None;
    };
    let (chain, issues) = StageChain::build(l, context, &res);
    // Its pairs while open; its own draw's intermediates must fit now (and again at its pop,
    // after its children's uploads).
    let (held, pop) = if drawing {
        (
            u64::from(charged) * pair_bytes(group.size),
            draw_bytes(group.size, &chain, at.out),
        )
    } else {
        (0, 0)
    };
    // Its stage inputs (the mask's matte, LUTs) are uploaded at its pop and stay for the frame:
    // charged now, beside its pairs, and not freed with them.
    let inputs = if drawing { input_bytes(&chain) } else { 0 };
    if let Err(bytes) = st.ledger.take(held + inputs, pop) {
        st.budget.give(group.size, charged);
        st.skips.push(super::over_memory(l, bytes, st.ledger.cap()));
        return None;
    }
    st.skips
        .extend(issues.into_iter().map(|c| part_skipped(l, c)));
    next.group = Some(Opened {
        layer: l,
        group,
        chain,
        step: at.step,
        charged,
        held,
        pop,
        side,
    });
    Some(next)
}

//! Masks' mattes (`matte` assets decoded like any source through the clip [`Sources`]' open
//! cache, at the matte time, handed over as owned luma) for `media.look` (6D Task 16). Not
//! yet: `LAYER_UNAVAILABLE {reason: notYet}`.

use std::sync::Arc;

use fin_compositor::{LayerIssue, MattePicture};
use fin_core::eval::{Layer, MaskPlan};

use super::pictures::{Ctx, not_yet};
use super::sources::Sources;

/// What this source keeps between frames and jobs (nothing yet).
#[derive(Default)]
pub(crate) struct State {}

pub(super) fn matte(
    _: &mut State,
    _: &Ctx<'_>,
    _: &mut Sources<'_>,
    _: &Layer,
    _: &MaskPlan,
) -> Result<Arc<MattePicture>, LayerIssue> {
    Err(not_yet())
}

//! Masks' mattes (`matte` assets decoded like any source, at the matte time) for `media.look` (6D
//! Task 16). Not yet: `LAYER_UNAVAILABLE {reason: notYet}`.

use fin_compositor::{LayerIssue, SourceFrame};
use fin_core::eval::{Layer, MaskPlan};
use fin_media::jobs::RenderManifest;

use super::pictures::not_yet;

pub(super) fn matte(
    _: &RenderManifest,
    _: &Layer,
    _: &MaskPlan,
) -> Result<SourceFrame<'static>, LayerIssue> {
    Err(not_yet())
}

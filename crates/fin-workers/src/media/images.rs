//! Image layers' pictures (PNG, JPEG and WebP through `fin-graphics::image`) for `media.look` (6D
//! Task 13): decoded images, cached by fingerprint in [`State`]. Not yet:
//! `LAYER_UNAVAILABLE {reason: notYet}`.

use fin_compositor::{LayerIssue, Picture};
use fin_core::eval::Layer;

use super::pictures::{Ctx, not_yet};

/// What this source keeps between frames and jobs (nothing yet).
#[derive(Default)]
pub(crate) struct State {}

pub(super) fn picture<'a>(
    _: &'a mut State,
    _: &Ctx<'_>,
    _: &Layer,
) -> Result<Picture<'a>, LayerIssue> {
    Err(not_yet())
}

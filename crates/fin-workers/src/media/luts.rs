//! `lut` effects' tables (the asset's `.cube` original, parsed and cached by fingerprint in
//! [`State`]) for `media.look` (6D Task 10). Not yet: `LAYER_UNAVAILABLE {reason: notYet}`.

use std::sync::Arc;

use fin_compositor::{LayerIssue, Lut3d};

use super::pictures::{Ctx, not_yet};

/// What this source keeps between frames and jobs (nothing yet).
#[derive(Default)]
pub(crate) struct State {}

pub(super) fn lut(_: &mut State, _: &Ctx<'_>, _: &str) -> Result<Arc<Lut3d>, LayerIssue> {
    Err(not_yet())
}

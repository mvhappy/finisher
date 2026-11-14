//! `lut` effects' tables (the asset's `.cube` original, parsed and cached by fingerprint) for
//! `media.look` (6D Task 10). Not yet: `LAYER_UNAVAILABLE {reason: notYet}`.

use std::sync::Arc;

use fin_compositor::{LayerIssue, Lut3d};
use fin_media::jobs::RenderManifest;

use super::pictures::not_yet;

pub(super) fn lut(_: &RenderManifest, _: &str) -> Result<Arc<Lut3d>, LayerIssue> {
    Err(not_yet())
}

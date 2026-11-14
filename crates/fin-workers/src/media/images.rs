//! Image layers' pictures (PNG, JPEG and WebP through `fin-graphics::image`) for `media.look` (6D
//! Task 13). Not yet: `LAYER_UNAVAILABLE {reason: notYet}`.

use fin_compositor::{LayerIssue, Picture};
use fin_core::eval::Layer;
use fin_media::jobs::RenderManifest;

use super::pictures::not_yet;

pub(super) fn picture(_: &RenderManifest, _: &Layer) -> Result<Picture<'static>, LayerIssue> {
    Err(not_yet())
}

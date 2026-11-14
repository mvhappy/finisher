//! Caption layers' bitmaps (`fin-captions::raster`) for `media.look` (6D Task 20). Not yet:
//! `LAYER_UNAVAILABLE {reason: notYet}`.

use fin_compositor::{LayerIssue, Picture};
use fin_core::eval::Layer;

use super::pictures::not_yet;

pub(super) fn picture(_: &Layer) -> Result<Picture<'static>, LayerIssue> {
    Err(not_yet())
}

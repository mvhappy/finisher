//! The mask's matte stage (6D Decision 9, Task 16): the matte's range-expanded luma, stretched
//! to the processed picture, choked, feathered, inverted, multiplying the picture's alpha last
//! in the chain. Not yet: the stage answers `LAYER_UNAVAILABLE {reason: notYet}`.

use fin_core::eval::{Layer, MaskPlan};
use fin_media::{Range, Size};

use super::{Resources, Stage, StageContext};
use crate::picture::not_yet;
use crate::source::LayerIssue;

/// A matte frame as the provider hands it over (owned, so it is held beside the layer's
/// picture): its 8-bit luma in the matte file's display orientation (its own rotation tag
/// applied), row-major, tight (`width × height` bytes), and the luma's range (the stage
/// expands limited range, Decision 9). A stage binds it as a [`super::StageInput::Matte`].
#[derive(Debug, Clone, PartialEq)]
pub struct MattePicture {
    pub size: Size,
    pub luma: Vec<u8>,
    pub range: Range,
}

pub(crate) fn build(
    _: &Layer,
    _: &MaskPlan,
    _: &StageContext,
    _: &Resources,
) -> Result<Stage, LayerIssue> {
    Err(not_yet())
}

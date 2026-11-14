//! The mask's matte stage (6D Decision 9, Task 16): the matte's range-expanded luma, stretched
//! to the processed picture, choked, feathered, inverted, multiplying the picture's alpha last
//! in the chain. Not yet: the stage answers `LAYER_UNAVAILABLE {reason: notYet}`.

use fin_core::eval::{Layer, MaskPlan};

use super::{Stage, StageContext};
use crate::picture::not_yet;
use crate::source::LayerIssue;

pub(crate) fn build(_: &Layer, _: &MaskPlan, _: &StageContext) -> Result<Stage, LayerIssue> {
    Err(not_yet())
}

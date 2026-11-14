//! The reference's `colorAdjust` stage (6D Task 9). Not yet: the stage table builds no
//! `colour_adjust` stage before that task, so nothing reaches [`apply`].

use super::mipchain::Image;
use crate::stages::Stage;

pub(crate) fn apply(_: &Stage, _: Image) -> Image {
    unreachable!("no colorAdjust stage is built before 6D Task 9")
}

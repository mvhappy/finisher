//! The reference's `lut` stage (6D Task 10). Not yet: the stage table builds no
//! `lut` stage before that task, so nothing reaches [`apply`].

use super::mipchain::Image;
use crate::stages::Stage;

pub(crate) fn apply(_: &Stage, _: Image) -> Image {
    unreachable!("no lut stage is built before 6D Task 10")
}

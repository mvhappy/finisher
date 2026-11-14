//! The reference's `blur` stage (6D Task 11). Not yet: the stage table builds no
//! `blur` stage before that task, so nothing reaches [`apply`].

use super::mipchain::Image;
use crate::stages::Stage;

pub(crate) fn apply(_: &Stage, _: Image) -> Image {
    unreachable!("no blur stage is built before 6D Task 11")
}

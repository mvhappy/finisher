//! The reference's matte stage (6D Task 16). Not yet: the stage table builds no
//! `matte` stage before that task, so nothing reaches [`apply`].

use super::mipchain::Image;
use crate::stages::Stage;

pub(crate) fn apply(_: &Stage, _: Image) -> Image {
    unreachable!("no matte stage is built before 6D Task 16")
}

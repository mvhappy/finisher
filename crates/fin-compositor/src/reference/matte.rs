//! The reference's matte stage (6D Task 16): one function per pass of the stage, picked
//! by the pass (its shader entry or index), reading the pass's picture, inputs and uniforms.
//! Not yet: the stage table builds no `matte` stage before that task, so nothing reaches
//! [`pass`].

use super::mipchain::Image;
use super::stages::Pass;

pub(crate) fn pass(_: &Pass<'_>) -> Image {
    unreachable!("no matte stage is built before 6D Task 16")
}

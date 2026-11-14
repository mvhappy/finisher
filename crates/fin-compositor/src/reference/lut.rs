//! The reference's `lut` stage (6D Task 10): one function per pass of the stage, picked
//! by the pass (its shader entry or index), reading the pass's picture, inputs and uniforms.
//! Not yet: the stage table builds no `lut` stage before that task, so nothing reaches
//! [`pass`].

use super::mipchain::Image;
use super::stages::Pass;

pub(crate) fn pass(_: &Pass<'_>) -> Image {
    unreachable!("no lut stage is built before 6D Task 10")
}

//! Test helpers behind the `testing` feature; never in a shipped build. The frame-id patterns
//! (spec §13.3) live in [`crate::frame_id`] (the quality check ships them) and are re-exported
//! here for the suites; flash/beep sync pairs for the A/V offset checks are in [`sync`].

mod matte;
pub mod sync;

pub use crate::frame_id::*;
pub use matte::{circle, circle_edge_distance, moving_circle};

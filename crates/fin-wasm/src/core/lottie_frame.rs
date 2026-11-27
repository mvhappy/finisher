//! The browser's Lottie layers (6F Task 17, Decision 19): what dotlottie-web draws, computed
//! here by the code the look's worker runs, so the client never re-derives a rule.
//!
//! - **The frame** ([`frame`]): `round_half_even(time × fr)` clamped to the template's frames
//!   (6D Decision 16), `fin_media::graphic_time` (one definition with `fin-graphics::lottie` and
//!   `fin-probe`), over the count thorvg reports (dotlottie-web's `totalFrames`, as the native
//!   worker reads thorvg's own).
//! - **The template and its slots** ([`LottieTemplate`]): read from the dotLottie archive, then
//!   prepared, instantiated with its text slots and given its slot document by `fin-graphics`'
//!   pure `lottie-plan`, as `fin-workers`' `media/lotties.rs` does.

use fin_core::Rational;
use fin_graphics::lottie::plan;
use fin_media::graphic_time;

/// The frame dotlottie-web draws at template time `time` of a template of rate `rate` and
/// `total` frames (thorvg's `op − ip`): frames count from the template's first, `0..`.
pub fn frame(time: Rational, rate: Rational, total: f32) -> u32 {
    let count = i64::from(plan::frame_count(total));
    graphic_time::frame_index(time, rate, 0, count) as u32
}

/// A template's `fr` as the exact rate the frame rule takes (`None` outside `0 < fr ≤ 1000`).
pub fn rate(fr: f64) -> Option<Rational> {
    graphic_time::template_rate(fr)
}

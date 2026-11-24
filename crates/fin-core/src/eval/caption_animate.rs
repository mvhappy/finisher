//! Caption animation presets (plan 6D Decision 19, sub-project 6 spec §4.3): each word's
//! `scale`, `offset`, `opacity` and `color` at an item-local time. With `u` the time since a
//! word's `start`:
//!
//! - `none`: nothing changes;
//! - `pop`: the active word's `scale = 1 + 0.15·sin(π·min(u / 0.15 s, 1))` (a 150 ms bump),
//!   others 1;
//! - `karaoke`: words with `start ≤ local` take the highlight (the text colour when there is
//!   none), later ones the text colour at `opacity` 0.6;
//! - `fade`: `opacity = clamp(u / 0.12 s, 0, 1)` for each word (0 before it is spoken);
//! - `slideUp`: every word `offset = [0, (1 − e)·0.5·lineHeight·size]` (px, down) and
//!   `opacity = e`, with `e = smoothstep(clamp(local / 0.2 s, 0, 1))`, `smoothstep(x) =
//!   x²(3 − 2x)`: the block rises in over its first 200 ms.
//!
//! Times compare as exact rationals (so a curve is at its end exactly at its edge); only the
//! fraction strictly inside a ramp becomes an `f64`. A render-float module
//! (`scripts/check-eval-floats.mjs`): `libm::` for the sine, so plans hash the same on every
//! platform and on wasm32.

use crate::error::CoreError;
use crate::eval::caption_paint::CaptionPaint;
use crate::eval::plan::WordPlan;
use crate::model::{CaptionAnimation, CaptionStyle};
use crate::time::Rational;

// The kinds' shapes below (peaks, spans, easing) are code, not table values: an animation kind's
// meaning is frozen under D5 and pinned by `captions_frozen.rs`' animation golden; a retune is
// a new kind or a new optional parameter (`captions::frozen_v1` module docs).
const POP_PEAK: f64 = 0.15;
const KARAOKE_LATER: f64 = 0.6;

fn ratio(num: i64, den: i64) -> Result<Rational, CoreError> {
    Rational::new(num, den)
}

/// `t / span` clamped to 0…1: exact at and beyond both ends, an `f64` strictly between.
fn progress(t: Rational, span: Rational) -> Result<f64, CoreError> {
    if t <= Rational::zero() {
        return Ok(0.0);
    }
    if t >= span {
        return Ok(1.0);
    }
    Ok(t.checked_div(span)?.to_f64())
}

/// Applies `style`'s animation to `words` at item-local time `local`.
pub(crate) fn animate(
    words: &mut [WordPlan],
    style: &CaptionStyle,
    paint: &CaptionPaint,
    local: Rational,
) -> Result<(), CoreError> {
    match style
        .animation
        .unwrap_or_else(crate::captions::frozen_v1::animation_default)
    {
        CaptionAnimation::None => {}
        CaptionAnimation::Pop => {
            let span = ratio(3, 20)?;
            for w in words.iter_mut().filter(|w| w.active) {
                let x = progress(local.checked_sub(w.start)?, span)?;
                if x < 1.0 {
                    w.scale = 1.0 + POP_PEAK * libm::sin(core::f64::consts::PI * x);
                }
            }
        }
        CaptionAnimation::Karaoke => {
            for w in words.iter_mut() {
                if w.start <= local {
                    w.color = paint.highlight;
                } else {
                    w.opacity = KARAOKE_LATER;
                }
            }
        }
        CaptionAnimation::Fade => {
            let span = ratio(3, 25)?;
            for w in words.iter_mut() {
                w.opacity = progress(local.checked_sub(w.start)?, span)?;
            }
        }
        CaptionAnimation::SlideUp => {
            let x = progress(local, ratio(1, 5)?)?;
            let e = x * x * (3.0 - 2.0 * x);
            let rise = 0.5 * style.text.line_height * style.text.size;
            for w in words.iter_mut() {
                w.offset = [0.0, (1.0 - e) * rise];
                w.opacity = e;
            }
        }
    }
    Ok(())
}

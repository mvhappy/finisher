//! A frame feed's size (plan 6B-2 Decision 13), in exact integer maths on the CPU so the host,
//! the worker and every GPU agree.

use fin_core::CoreError;

use super::{MIN_FEED_SIDE, limit};
use crate::info::Size;

fn even_down(v: u64) -> u64 {
    v & !1
}

/// The feed's size for a source shown at `display` (`MediaInfo.video.display`: rotation and
/// pixel aspect applied) and a longest side of `max_side`: the longest side is
/// `min(max_side, the display's longest side)` rounded down to even (never upscaled), the
/// other keeps the display aspect, rounded to the nearest even (halves up), at least 16 and at
/// most the display's own side rounded down to even. `MEDIA_LIMIT {limit: frameFeedSize}` when
/// a display side is under 16.
pub fn feed_size(display: Size, max_side: u16) -> Result<Size, CoreError> {
    let min = MIN_FEED_SIDE as u64;
    let (w, h) = (display.width as u64, display.height as u64);
    if w < min || h < min {
        return Err(limit(
            "frameFeedSize",
            format!(
                "a frame feed needs a picture of at least {min} × {min}, not {} × {}",
                display.width, display.height
            ),
            w.min(h),
            min,
        ));
    }
    let longest = w.max(h);
    let cap = even_down((max_side as u64).max(min).min(longest));
    let side = |v: u64| {
        if v == longest {
            return cap;
        }
        let nearest = 2 * ((v * cap + longest) / (2 * longest));
        nearest.clamp(min, even_down(v))
    };
    let (fw, fh) = if w >= h {
        (cap, side(h))
    } else {
        (side(w), cap)
    };
    Ok(Size::new(fw as u32, fh as u32))
}

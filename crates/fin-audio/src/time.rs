//! Rational time to sample index.

use fin_core::{CoreError, Rational};

use crate::RATE;

// The mix and the export's range arithmetic share one sample rule and one rate.
const _: () = assert!(RATE as i64 == fin_media::jobs::render::RENDER_AUDIO_RATE);

/// `round_half_up(t × 48000)`, exact (never through a float): `floor((2·n·48000 + d) / 2d)`
/// for `t = n/d`. `TIME_OVERFLOW` when the index does not fit an `i64`. The rule is
/// `fin_media::jobs::render::audio_sample_at`, so the mix and an export's range agree by
/// construction.
pub fn sample_at(t: Rational) -> Result<i64, CoreError> {
    fin_media::jobs::render::audio_sample_at(t)
}

/// `TIME_OVERFLOW`: a sample index (or an exclusive end of a sample range) past `i64`.
pub(crate) fn time_overflow() -> CoreError {
    CoreError::new("TIME_OVERFLOW", "a time does not fit a 64-bit sample index")
        .with_fix("use a smaller time")
}

/// `at + frames`, the exclusive end of a sample range, or `TIME_OVERFLOW` when it does not
/// fit an `i64`.
pub(crate) fn range_end(at: i64, frames: u64) -> Result<i64, CoreError> {
    i64::try_from(frames)
        .ok()
        .and_then(|f| at.checked_add(f))
        .ok_or_else(time_overflow)
}

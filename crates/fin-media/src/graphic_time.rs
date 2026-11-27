//! A graphic template's time (6D Decision 16, 6F Decision 19): the frame a Lottie template
//! draws at a plan time, and the template's frame rate as an exact rational. Pure, so the one
//! definition serves native (`fin-graphics::lottie`, `fin-probe`, the look's worker) and the
//! browser (`fin-wasm::core::lottie_frame`, whose frame dotlottie-web draws) alike
//! (`fin-wasm/tests/lottie_frame.rs` `lottie_frame_rule_one_definition`).

use fin_core::Rational;

/// The frame of a template time: `round_half_even(time × rate)` frames after `ip`, clamped
/// to `[ip, op − 1]` (a template that has ended holds its last frame; one not yet started its
/// first). Exact: the product is taken in `i128` (each factor's numerator and denominator is
/// below 2⁶³ in magnitude, so each product is below 2¹²⁶ and the rounding's `2 × remainder`
/// below 2¹²⁷), whatever an `i64` rational could hold.
pub fn frame_index(time: Rational, rate: Rational, ip: i64, op: i64) -> i64 {
    let last = op.saturating_sub(1).max(ip);
    let num = i128::from(time.num()) * i128::from(rate.num());
    let den = i128::from(time.den()) * i128::from(rate.den());
    let n = if den > 0 {
        round_half_even(num, den)
    } else {
        round_half_even(-num, -den)
    };
    let f = i128::from(ip).saturating_add(n);
    f.clamp(i128::from(ip), i128::from(last)) as i64
}

/// `num / den` (den > 0) rounded to the nearest integer, ties to even.
fn round_half_even(num: i128, den: i128) -> i128 {
    let (q, r) = (num.div_euclid(den), num.rem_euclid(den));
    match (2 * r).cmp(&den) {
        std::cmp::Ordering::Less => q,
        std::cmp::Ordering::Greater => q + 1,
        std::cmp::Ordering::Equal => q + (q & 1),
    }
}

/// A template's `fr` as an exact rate: a whole rate exactly, an NTSC rate as its rational
/// (`fin_core::ntsc_rate`), else to a thousandth; `None` outside `0 < fr ≤ 1000`.
pub fn template_rate(fr: f64) -> Option<Rational> {
    if !(fr > 0.0 && fr <= 1000.0) {
        return None;
    }
    if (fr - fr.round()).abs() < 1e-6 {
        return Rational::new(fr.round() as i64, 1).ok();
    }
    if let Some(ntsc) = fin_core::ntsc_rate(fr) {
        return Some(ntsc);
    }
    Rational::new((fr * 1000.0).round() as i64, 1000).ok()
}

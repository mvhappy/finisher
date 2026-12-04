//! IEEE binary16 rounding (6D Decision 7): a LUT's table is rounded through `f16` once, when
//! it is fetched, so the GPU's `rgba16float` texture and the reference read the same values.
//! Integer bit operations only: the same on every platform.

/// `v` as IEEE binary16 bits, rounded to nearest, ties to even (exact for the `f16`-rounded
/// values a LUT holds); overflow is infinity, NaN stays NaN.
pub fn f16_bits(v: f32) -> u16 {
    let b = v.to_bits();
    let sign = ((b >> 16) & 0x8000) as u16;
    let exp = ((b >> 23) & 0xff) as i32;
    let man = b & 0x7f_ffff;
    if exp == 0xff {
        return sign | 0x7c00 | if man != 0 { 0x200 } else { 0 };
    }
    let e = exp - 127 + 15;
    if e >= 0x1f {
        return sign | 0x7c00;
    }
    let round = |kept: u32, rem: u32, half: u32| {
        kept + u32::from(rem > half || (rem == half && kept & 1 == 1))
    };
    if e <= 0 {
        if e < -10 {
            return sign;
        }
        // A subnormal: the 24-bit significand in units of 2^-24.
        let m = man | 0x80_0000;
        let shift = (14 - e) as u32;
        let kept = m >> shift;
        let r = round(kept, m & ((1 << shift) - 1), 1 << (shift - 1));
        return sign | r as u16;
    }
    let kept = ((e as u32) << 10) | (man >> 13);
    // A carry out of the significand moves to the next exponent (or to infinity), as it should.
    sign | round(kept, man & 0x1fff, 0x1000) as u16
}

/// The value of the binary16 `bits` as `f32` (exact: every `f16` is an `f32`).
pub fn f16_value(bits: u16) -> f32 {
    let sign = u32::from(bits & 0x8000) << 16;
    let exp = u32::from((bits >> 10) & 0x1f);
    let man = u32::from(bits & 0x3ff);
    let magnitude = match exp {
        // Zero or a subnormal: `man × 2⁻²⁴`, exact (a power of two times a small integer).
        0 => (man as f32 * f32::from_bits(0x3380_0000)).to_bits(),
        0x1f => 0x7f80_0000 | man << 13,
        _ => (exp + 127 - 15) << 23 | man << 13,
    };
    f32::from_bits(sign | magnitude)
}

/// `v` rounded to the nearest `f16` (ties to even) and back: overflow is infinity, NaN stays
/// NaN.
pub fn f16_round(v: f32) -> f32 {
    f16_value(f16_bits(v))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f16_bits_of_known_values() {
        for (v, bits) in [
            (0.0f32, 0x0000u16),
            (-0.0, 0x8000),
            (1.0, 0x3c00),
            (0.5, 0x3800),
            (-2.0, 0xc000),
            (65504.0, 0x7bff),
            (65520.0, 0x7c00),
            (f32::INFINITY, 0x7c00),
            (6.103_515_6e-5, 0x0400),
            (5.960_464_5e-8, 0x0001),
            (2.0e-8, 0x0000),
            (1.0 + 1.0 / 2048.0, 0x3c00),
            (1.0 + 3.0 / 2048.0, 0x3c02),
            (1.0 / 3.0, 0x3555),
        ] {
            assert_eq!(f16_bits(v), bits, "{v}");
        }
        assert_eq!(f16_bits(f32::NAN) & 0x7c00, 0x7c00);
        assert_ne!(f16_bits(f32::NAN) & 0x3ff, 0);
    }

    /// Every `f16` but NaN survives the round trip; NaN stays NaN.
    #[test]
    fn every_pattern_round_trips() {
        for bits in 0..=u16::MAX {
            let v = f16_value(bits);
            if bits & 0x7c00 == 0x7c00 && bits & 0x3ff != 0 {
                assert!(v.is_nan(), "{bits:#06x}");
            } else {
                assert_eq!(f16_bits(v), bits, "{bits:#06x}: {v}");
                assert_eq!(f16_round(v).to_bits(), v.to_bits(), "{bits:#06x}");
            }
        }
    }

    #[test]
    fn rounds_to_nearest_even() {
        assert_eq!(f16_value(0x3c00), 1.0);
        assert_eq!(f16_value(0x0001), 5.960_464_5e-8);
        assert_eq!(f16_value(0x7bff), 65504.0);
        assert_eq!(f16_round(0.1), 0.099_975_586);
        assert_eq!(f16_round(1.0 + 1.0 / 2048.0), 1.0);
        assert_eq!(f16_round(1e6), f32::INFINITY);
        assert!(f16_round(f32::NAN).is_nan());
    }
}

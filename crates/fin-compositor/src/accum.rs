//! Premultiplied RGBA accumulation (6D Decision 4), the reference's definition (scalar `f32` in
//! a fixed order); `blend.wgsl` and the fixed-function blend states are its GPU twin.
//!
//! The top-level frame starts opaque black, a group transparent. A layer composites with the
//! W3C general formula on its straight colour `Cs` and alpha `αs` (coverage × opacity × the
//! picture's alpha) over the backdrop's straight colour `Cb` and alpha `αb`:
//! `co = αs·(1 − αb)·Cs + αs·αb·B(Cb, Cs) + (1 − αs)·αb·Cb`, `αo = αs + αb·(1 − αs)`; `add` is
//! `co = αs·Cs + αb·Cb`, never through `B = Cb + Cs`. Over an opaque backdrop (`αb = 1`) the
//! operation order is 6A's (`cb·(1 − αs) + αs·B(cb, Cs)`, `add` `cb + αs·Cs`, alpha 1), so 6A's
//! renders keep their bytes.

use fin_core::BlendMode;
use fin_media::colour::convert::{from_linear, to_linear};

/// Where an accumulation starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Start {
    /// `[0, 0, 0, 1]`: the top-level frame.
    #[default]
    OpaqueBlack,
    /// `[0, 0, 0, 0]`: a group (nested timeline).
    Transparent,
}

impl Start {
    /// The premultiplied texel the accumulation starts with.
    pub fn texel(self) -> [f32; 4] {
        match self {
            Start::OpaqueBlack => [0.0, 0.0, 0.0, 1.0],
            Start::Transparent => [0.0; 4],
        }
    }
}

/// The separable blend function `B(cb, cs)` on straight colour (W3C Compositing).
pub fn mode(m: BlendMode, cb: f32, cs: f32) -> f32 {
    match m {
        BlendMode::Normal => cs,
        BlendMode::Multiply => cb * cs,
        BlendMode::Screen => cb + cs - cb * cs,
        BlendMode::Overlay => {
            if cb <= 0.5 {
                2.0 * cb * cs
            } else {
                1.0 - 2.0 * (1.0 - cb) * (1.0 - cs)
            }
        }
        BlendMode::Darken => cb.min(cs),
        BlendMode::Lighten => cb.max(cs),
        BlendMode::Add => cb + cs,
    }
}

/// Straight colour from premultiplied `c` at alpha `a`: `c / a`, or 0 when `a` is 0 (an
/// explicit branch: no NaN on the hashed path).
pub fn unpremultiply(c: f32, a: f32) -> f32 {
    if a > 0.0 { c / a } else { 0.0 }
}

/// Composites straight colour `cs` at alpha `a` onto the premultiplied `dst` with mode `m`.
pub fn composite(m: BlendMode, dst: [f32; 4], cs: [f32; 3], a: f32) -> [f32; 4] {
    let ab = dst[3];
    if ab == 1.0 {
        // 6A's operation order over the opaque frame.
        let [r, g, b] = [0, 1, 2].map(|k| match m {
            BlendMode::Add => dst[k] + a * cs[k],
            _ => dst[k] * (1.0 - a) + a * mode(m, dst[k], cs[k]),
        });
        return [r, g, b, 1.0];
    }
    let [r, g, b] = [0, 1, 2].map(|k| match m {
        BlendMode::Add => a * cs[k] + dst[k],
        _ => {
            let cb = unpremultiply(dst[k], ab);
            a * (1.0 - ab) * cs[k] + a * ab * mode(m, cb, cs[k]) + (1.0 - a) * dst[k]
        }
    });
    [r, g, b, a + ab * (1.0 - a)]
}

/// A crossfade's mix of premultiplied values: `dst + w·(blended − dst)`, display-encoded.
pub fn mix_encoded(dst: [f32; 4], blended: [f32; 4], w: f32) -> [f32; 4] {
    [0, 1, 2, 3].map(|k| dst[k] + w * (blended[k] - dst[k]))
}

/// A dissolve's mix in premultiplied linear light (BT.1886): `L = (1 − w)·αd·lin(Cd) +
/// w·αb·lin(Cb)`, `αm = αd + w·(αb − αd)`, the texel `from_linear(L / αm)·αm` (0 where `αm` is 0),
/// so a side weighs by its alpha and transparency never darkens the mix (RENDER-5). As a lerp
/// of the straight linear colours by `w·αb / αm`, which is `w` when the alphas are equal: then
/// (and for two opaque values, 6A's mix with alpha 1) the operation order is the plain lerp's.
///
/// Numerical limits (f32): the form is the formula's algebra, not its rounding. Where `αm`
/// cancels to 0 or below (e.g. `αd = 1`, `αb = 1e-8`, `w = 1`) the texel is 0, and a tiny `αm`
/// gives a finite colour scaled by it, far below the 8-bit output quantum. Callers never mix
/// at `w` of 0 or 1: `transition::mix` takes the side itself there.
pub fn mix_linear(dst: [f32; 4], blended: [f32; 4], w: f32) -> [f32; 4] {
    let lerp = |d: f32, b: f32, w: f32| {
        let (d, b) = (to_linear(d), to_linear(b));
        from_linear(d + w * (b - d))
    };
    if dst[3] == 1.0 && blended[3] == 1.0 {
        let [r, g, b] = [0, 1, 2].map(|k| lerp(dst[k], blended[k], w));
        return [r, g, b, 1.0];
    }
    let a = dst[3] + w * (blended[3] - dst[3]);
    if a <= 0.0 {
        return [0.0; 4];
    }
    let wc = if dst[3] == blended[3] {
        w
    } else {
        w * blended[3] / a
    };
    let [r, g, b] = [0, 1, 2].map(|k| {
        let c = lerp(
            unpremultiply(dst[k], dst[3]),
            unpremultiply(blended[k], blended[3]),
            wc,
        );
        c * a
    });
    [r, g, b, a]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Near-transparent sides stay finite and in range at every weight, and an alpha that
    /// cancels to 0 gives the zero texel (review follow-up to RENDER-5).
    #[test]
    fn dissolve_near_zero_alpha_is_finite() {
        let (d, b) = ([1.0, 0.0, 0.0, 1.0], [1e-8, 0.0, 0.0, 1e-8]);
        for k in 0..=64 {
            let w = k as f32 / 64.0;
            for m in [
                mix_linear(d, b, w),
                mix_linear(b, d, w),
                mix_linear(b, b, w),
            ] {
                assert!(
                    m.iter().all(|v| v.is_finite() && (0.0..=1.0).contains(v)),
                    "{w}: {m:?}"
                );
                assert!(m[0] <= m[3] + 1e-6, "premultiplied at {w}: {m:?}");
            }
        }
        assert_eq!(mix_linear(d, b, 1.0), [0.0; 4]);
        assert_eq!(mix_linear([0.0; 4], [0.0; 4], 0.5), [0.0; 4]);
    }

    /// Mixing two equal values gives them back; opaque mixes keep alpha 1.
    #[test]
    fn mixes_at_their_ends() {
        let (d, b) = ([0.2, 0.4, 0.6, 0.8], [0.1, 0.0, 0.3, 0.5]);
        assert_eq!(mix_encoded(d, b, 0.0), d);
        assert_eq!(mix_encoded(d, b, 1.0), b);
        assert_eq!(mix_linear([0.2, 0.4, 0.6, 1.0], [1.0; 4], 0.3)[3], 1.0);
        let half = mix_linear([0.0; 4], [0.5, 0.25, 0.0, 0.5], 0.5);
        assert_eq!(half[3], 0.25);
        assert!(half.iter().all(|v| v.is_finite()));
    }

    /// The straight colour of a dissolve's mix is the alpha-weighted average in linear light
    /// (RENDER-5): opaque red into transparent keeps its red at half alpha, and a half-alpha
    /// side weighs half as much as an opaque one. Two transparent sides mix to transparent.
    #[test]
    fn dissolve_weights_colour_by_alpha() {
        let red_into_clear = mix_linear([1.0, 0.0, 0.0, 1.0], [0.0; 4], 0.5);
        let want = [0.5, 0.0, 0.0, 0.5];
        assert!(
            red_into_clear
                .iter()
                .zip(want)
                .all(|(g, w)| (g - w).abs() < 1e-6),
            "{red_into_clear:?}"
        );
        assert_eq!(mix_linear([0.0; 4], [0.0; 4], 0.5), [0.0; 4]);
        let (lo, up, w) = ([0.2, 0.5, 0.9, 1.0], [0.4, 0.1, 0.0, 0.5], 0.5);
        let got = mix_linear(lo, up, w);
        let am = 0.75_f32;
        assert_eq!(got[3], am);
        for k in 0..3 {
            let (l, u) = (to_linear(lo[k]), to_linear(up[k] / up[3]));
            let want = from_linear(((1.0 - w) * 1.0 * l + w * up[3] * u) / am);
            assert!((got[k] / am - want).abs() < 1e-6, "{k}: {got:?} vs {want}");
        }
    }

    /// Sides of equal alpha mix as before RENDER-5, to the bit: straight colours lerped in
    /// linear light by `w`, premultiplied by the shared alpha.
    #[test]
    fn dissolve_of_equal_alpha_unchanged() {
        for (d, b, w) in [
            ([0.1, 0.3, 0.2, 0.6], [0.5, 0.0, 0.25, 0.6], 0.3),
            ([0.2, 0.4, 0.6, 1.0], [0.9, 0.1, 0.5, 1.0], 0.7),
            ([0.0, 0.05, 0.1, 0.2], [0.2, 0.1, 0.0, 0.2], 0.5),
        ] {
            let a = d[3];
            let lerp = |x: f32, y: f32| {
                let (x, y) = (to_linear(x), to_linear(y));
                from_linear(x + w * (y - x))
            };
            let want: [f32; 4] = if a == 1.0 {
                [lerp(d[0], b[0]), lerp(d[1], b[1]), lerp(d[2], b[2]), 1.0]
            } else {
                let c = |k: usize| lerp(unpremultiply(d[k], a), unpremultiply(b[k], a)) * a;
                [c(0), c(1), c(2), a]
            };
            assert_eq!(mix_linear(d, b, w), want, "{d:?} {b:?} {w}");
        }
    }
}

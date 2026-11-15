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

/// A dissolve's mix: the straight colours mixed in linear light (BT.1886) and re-encoded, then
/// premultiplied by the mixed alpha. Two opaque values mix as 6A's did (alpha 1).
pub fn mix_linear(dst: [f32; 4], blended: [f32; 4], w: f32) -> [f32; 4] {
    let lerp = |d: f32, b: f32| {
        let (d, b) = (to_linear(d), to_linear(b));
        from_linear(d + w * (b - d))
    };
    if dst[3] == 1.0 && blended[3] == 1.0 {
        let [r, g, b] = [0, 1, 2].map(|k| lerp(dst[k], blended[k]));
        return [r, g, b, 1.0];
    }
    let a = dst[3] + w * (blended[3] - dst[3]);
    let [r, g, b] = [0, 1, 2].map(|k| {
        let c = lerp(
            unpremultiply(dst[k], dst[3]),
            unpremultiply(blended[k], blended[3]),
        );
        c * a
    });
    [r, g, b, a]
}

#[cfg(test)]
mod tests {
    use super::*;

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
}

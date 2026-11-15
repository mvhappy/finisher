//! Where one clip layer lands in the output (spec §5.1), shared by both compositors so they take
//! the same samples: the cropped quad, the inverse matrix, the explicit sampling level, the
//! pixels it may touch and the transition weight. All `f64` (`f32` for the weight), computed
//! once per layer in Rust; the GPU path only converts them to `f32` uniforms.

use fin_core::eval::{Layer, Role, TransitionState};
use fin_core::{Curve, Resolution, TransitionKind};
use fin_media::{Rotation, Size};

use crate::geometry::{base_box, crop_quad, invert, layer_matrix};
use crate::mips::mip_level;

/// One layer's geometry in output pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// The cropped item's corners in output pixels, in order around the quad.
    pub quad: [[f64; 2]; 4],
    /// Output pixels to coded-normalised source coordinates.
    pub inverse: [f64; 9],
    /// The explicit sampling level `L` (0 for magnification).
    pub level: f64,
    /// The output pixels the layer may touch, `[x0, y0, x1, y1)`, clipped to the output (empty
    /// when the layer is off-frame): the quad's bounds widened by one pixel.
    pub bounds: [i64; 4],
    /// Coded-normalised source coordinates to frame (timeline) pixels: the layer matrix before
    /// the output scale ([`axis_scale`]).
    pub frame_matrix: [f64; 9],
}

/// Frame (plan resolution) to output pixels.
fn scale_to(out: Size, frame: Resolution, m: &mut [f64; 9]) {
    let (sx, sy) = (
        out.width as f64 / frame.width.max(1) as f64,
        out.height as f64 / frame.height.max(1) as f64,
    );
    for c in 0..3 {
        m[c] *= sx;
        m[3 + c] *= sy;
    }
}

/// The placement of layer `l` whose picture is `coded` pixels shown at `display` size (for
/// video `display_size(coded, rotation, pixel_aspect)`) with display `rotation`; `None` when
/// the crop leaves nothing or the matrix is singular.
pub fn place(
    l: &Layer,
    coded: Size,
    display: Size,
    rotation: Rotation,
    frame: Resolution,
    out: Size,
) -> Option<Placement> {
    let base = base_box(display, frame, l.fit);
    let mut quad = crop_quad(&l.transform, base, frame, &l.crop)?;
    let (sx, sy) = (
        out.width as f64 / frame.width.max(1) as f64,
        out.height as f64 / frame.height.max(1) as f64,
    );
    for p in &mut quad {
        *p = [p[0] * sx, p[1] * sy];
    }
    let frame_matrix = layer_matrix(&l.transform, base, frame, rotation);
    let mut m = frame_matrix;
    scale_to(out, frame, &mut m);
    let inverse = invert(&m)?;
    let level = mip_level(&m, coded);
    let (w, h) = (out.width as i64, out.height as i64);
    let lo = |k: usize| {
        quad.iter()
            .map(|p| p[k])
            .fold(f64::INFINITY, f64::min)
            .floor() as i64
            - 1
    };
    let hi = |k: usize| {
        quad.iter()
            .map(|p| p[k])
            .fold(f64::NEG_INFINITY, f64::max)
            .ceil() as i64
            + 1
    };
    let bounds = [lo(0).max(0), lo(1).max(0), hi(0).min(w), hi(1).min(h)];
    Some(Placement {
        quad,
        inverse,
        level,
        bounds,
        frame_matrix,
    })
}

/// Whether `l` lands nowhere whatever its picture: the crop leaves nothing, or the scale is 0
/// (or not finite) on an axis, so the layer matrix is singular. When true, [`place`] is `None`
/// for every picture; the walk asks for no LUT or matte for such a layer.
pub fn never_placed(l: &Layer) -> bool {
    let c = &l.crop;
    let [sx, sy] = l.transform.scale;
    1.0 - c.right <= c.left || 1.0 - c.bottom <= c.top || !(sx * sy).is_finite() || sx * sy == 0.0
}

/// Timeline pixels per processed pixel along the picture's two coded axes (6D Decision 5),
/// for a layer placed by `p` whose picture is processed at `processed` texels (the ingested
/// picture's mip level `⌊L⌋`, [`crate::stages::StageChain::processed_size`]). A length of `r`
/// timeline pixels (`blur.radius`, `mask.choke`, `mask.feather`) is `r / s_x` processed pixels
/// along x and `r / s_y` along y, so an effect looks the same at any output size and source
/// resolution (anisotropic in source space under a non-uniform scale, round on screen).
pub fn axis_scale(p: &Placement, processed: Size) -> [f64; 2] {
    let m = &p.frame_matrix;
    let (w, h) = (
        processed.width.max(1) as f64,
        processed.height.max(1) as f64,
    );
    [
        (m[0] * m[0] + m[3] * m[3]).sqrt() / w,
        (m[1] * m[1] + m[4] * m[4]).sqrt() / h,
    ]
}

impl Placement {
    /// Whether no output pixel can be touched.
    pub fn is_empty(&self) -> bool {
        self.bounds[0] >= self.bounds[2] || self.bounds[1] >= self.bounds[3]
    }
}

/// A layer's transition weight (spec §5.1 step 8; 6D Decisions 4 and 10, owner answers
/// 2026-11-14), the one rule both compositors and adjustment layers take: the incoming side
/// `curve(p)` (`p` linear, `√p` equal power), the outgoing side its mirror `curve(1 − p)`
/// (`1 − p`, `√(1 − p)`), so the two sum to 1 under a linear curve and their squares do under
/// equal power. Each side is mixed with what is below it by its weight, so an outgoing clip
/// fades out over the window instead of vanishing when it ends (under an incoming adjustment
/// layer, which never covers it, too).
pub fn weight(t: &TransitionState) -> f32 {
    let p = t.progress.clamp(0.0, 1.0);
    let x = match t.role {
        Role::In => p,
        Role::Out => 1.0 - p,
    };
    (match t.curve {
        Curve::Linear => x,
        Curve::EqualPower => x.sqrt(),
    }) as f32
}

/// How a clip layer in a transition is drawn: not at all (weight 0), as without a transition
/// (no transition, or weight 1, so a window's ends are bit-exact to the layers alone), or
/// mixed with what is below it by its [`weight`] (`crossfade` in display-encoded values,
/// `dissolve` in linear light; 6D Decision 4).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mix {
    Hidden,
    Plain,
    Weighted { kind: TransitionKind, weight: f32 },
}

/// The [`Mix`] of a layer in `t` (`None`: not in a transition).
pub fn mix(t: Option<&TransitionState>) -> Mix {
    let Some(t) = t else { return Mix::Plain };
    let w = weight(t);
    if w.is_nan() || w <= 0.0 {
        Mix::Hidden
    } else if w >= 1.0 {
        Mix::Plain
    } else {
        Mix::Weighted {
            kind: t.kind,
            weight: w,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(curve: Curve, progress: f64, role: Role) -> TransitionState {
        TransitionState {
            id: "tr1".into(),
            kind: TransitionKind::Crossfade,
            curve,
            progress,
            role,
        }
    }

    /// Outgoing mirrors incoming: `1 − p` and `p` sum to 1, `√(1 − p)` and `√p` square to 1.
    #[test]
    fn outgoing_mirrors_incoming() {
        for p in [0.0, 0.1, 0.25, 0.5, 0.9, 1.0] {
            let w = |c, r| f64::from(weight(&state(c, p, r)));
            let (o, i) = (w(Curve::Linear, Role::Out), w(Curve::Linear, Role::In));
            assert!((o + i - 1.0).abs() < 1e-6, "linear at {p}");
            let (o, i) = (
                w(Curve::EqualPower, Role::Out),
                w(Curve::EqualPower, Role::In),
            );
            assert!((o * o + i * i - 1.0).abs() < 1e-6, "equal power at {p}");
        }
        assert_eq!(weight(&state(Curve::EqualPower, 0.75, Role::Out)), 0.5);
        assert_eq!(weight(&state(Curve::Linear, 0.25, Role::Out)), 0.75);
    }

    /// The ends draw nothing or the plain layer; out-of-range progress is clamped.
    #[test]
    fn mix_at_the_ends() {
        assert_eq!(mix(None), Mix::Plain);
        assert_eq!(mix(Some(&state(Curve::Linear, 0.0, Role::Out))), Mix::Plain);
        assert_eq!(mix(Some(&state(Curve::Linear, 0.0, Role::In))), Mix::Hidden);
        assert_eq!(
            mix(Some(&state(Curve::Linear, 1.0, Role::Out))),
            Mix::Hidden
        );
        assert_eq!(
            mix(Some(&state(Curve::EqualPower, 2.0, Role::In))),
            Mix::Plain
        );
        assert_eq!(
            mix(Some(&state(Curve::Linear, 0.25, Role::In))),
            Mix::Weighted {
                kind: TransitionKind::Crossfade,
                weight: 0.25
            }
        );
    }
}

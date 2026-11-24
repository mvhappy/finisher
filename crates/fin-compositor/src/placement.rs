//! Where one clip layer lands in the output (spec §5.1), shared by both compositors so they take
//! the same samples: the cropped quad, the inverse matrix, the explicit sampling level, the
//! pixels it may touch and the transition weight ([`weight`], [`ease`]). All `f64` (`f32` for
//! the weight), computed once per layer in Rust; the GPU path only converts them to `f32`
//! uniforms.

#[cfg(test)]
use fin_core::TransitionKind;
use fin_core::eval::{Layer, PlanCrop, PlanTransform, Role, TransitionState};
use fin_core::{Curve, Fit, Resolution};
use fin_media::{Rotation, Size};

use crate::geometry::{RectF64, base_box, crop_quad, invert, layer_matrix, orientation};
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
    place_in(l, coded, display, rotation, None, frame, out)
}

/// [`place`] for a picture that covers only `part` of its base box (display px; a caption's
/// block or word quad, [`crate::PartPicture`], 6D Task 20): the layer's transform and crop are
/// the whole box's (so a caption, whose box is the frame, moves about the frame centre), and the
/// picture is that box's `part`, cropped where the crop cuts it. `None` as [`place`], or when
/// the crop leaves nothing of `part`.
pub fn place_in(
    l: &Layer,
    coded: Size,
    display: Size,
    rotation: Rotation,
    part: Option<RectF64>,
    frame: Resolution,
    out: Size,
) -> Option<Placement> {
    let whole = base_box(display, frame, l.fit);
    let sub;
    let (base, transform, crop) = match part {
        None => (whole, &l.transform, &l.crop),
        Some(r) => {
            sub = sub_box(l, whole, display, r)?;
            (sub.0, &sub.1, &sub.2)
        }
    };
    let mut quad = crop_quad(transform, base, frame, crop)?;
    let (sx, sy) = (
        out.width as f64 / frame.width.max(1) as f64,
        out.height as f64 / frame.height.max(1) as f64,
    );
    for p in &mut quad {
        *p = [p[0] * sx, p[1] * sy];
    }
    let frame_matrix = layer_matrix(transform, base, frame, rotation);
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

/// The box `part` (display px of a picture of `display` px) covers in base box `whole`, with
/// the layer's anchor and crop re-expressed in it: the anchor's point and the crop's edges
/// stay where they are in `whole`, so the layer matrix of the sub-box is the whole box's
/// restricted to it. `None` when the crop leaves nothing of the part.
fn sub_box(
    l: &Layer,
    whole: RectF64,
    display: Size,
    part: RectF64,
) -> Option<(RectF64, PlanTransform, PlanCrop)> {
    let (kx, ky) = (
        whole.width / f64::from(display.width.max(1)),
        whole.height / f64::from(display.height.max(1)),
    );
    let sub = RectF64 {
        x: whole.x + part.x * kx,
        y: whole.y + part.y * ky,
        width: part.width * kx,
        height: part.height * ky,
    };
    if !(sub.width > 0.0 && sub.height > 0.0) {
        return None;
    }
    // A whole-box fraction `f` along x is `(whole.x + f·whole.width − sub.x) / sub.width` of
    // the sub-box (likewise y).
    let ux = |f: f64| (whole.x + f * whole.width - sub.x) / sub.width;
    let uy = |f: f64| (whole.y + f * whole.height - sub.y) / sub.height;
    let mut t = l.transform;
    t.anchor = [ux(t.anchor[0]), uy(t.anchor[1])];
    let c = &l.crop;
    let (u0, u1) = (ux(c.left).max(0.0), ux(1.0 - c.right).min(1.0));
    let (v0, v1) = (uy(c.top).max(0.0), uy(1.0 - c.bottom).min(1.0));
    if u1 <= u0 || v1 <= v0 {
        return None;
    }
    let crop = PlanCrop {
        left: u0,
        right: 1.0 - u1,
        top: v0,
        bottom: 1.0 - v1,
    };
    Some((sub, t, crop))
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

/// Where a layer's matte stage reads its matte (6D Decision 9): the affine map `[a, b, c, d, e,
/// f]` from a texel centre `(x + ½, y + ½)` of the picture the stage writes (`size` texels, in
/// the source's **coded** orientation) to the matte's pixel coordinates (`mx = a·x + b·y + c`,
/// `my = d·x + e·y + f`, texel centres at `i + ½`), for a source shown with display `rotation`
/// and a matte of `matte` pixels in the **display** orientation. The texel's coded-normalised
/// coordinates go through the layer matrix's own coded → display map (`geometry`'s orientation,
/// the inverse of the rotation the matte's producer saw undone) onto the display box, which
/// the matte is stretched over. The pixel aspect stretches the display box along one axis
/// only, so in display-normalised coordinates it cancels: a matte drawn for the displayed
/// picture (2:1 pixels shown twice as wide) lands on it without a term of its own. A picture
/// that is a `part` of its display box (a caption's block raster in the frame, 6D Task 20:
/// [`part_in_display`]) is placed in the box first, so the matte stays fixed on the box (the
/// frame) whatever the part's bounds. One function for both compositors (the shader takes it
/// as uniforms).
pub fn matte_mapping(
    rotation: Rotation,
    size: Size,
    matte: Size,
    part: Option<[f64; 4]>,
) -> [f64; 6] {
    let o = orientation(rotation);
    let (sw, sh) = (f64::from(size.width.max(1)), f64::from(size.height.max(1)));
    let [px, py, pw, ph] = part.unwrap_or([0.0, 0.0, 1.0, 1.0]);
    let (mw, mh) = (
        f64::from(matte.width.max(1)),
        f64::from(matte.height.max(1)),
    );
    // diag(mw, mh) · P · O · diag(1 / sw, 1 / sh), P the part's place in the box.
    let (ax, ay) = (mw * pw, mh * ph);
    [
        ax * o[0] / sw,
        ax * o[1] / sh,
        mw * px + ax * o[2],
        ay * o[3] / sw,
        ay * o[4] / sh,
        mh * py + ay * o[5],
    ]
}

/// A part's rectangle `rect` (display px) in its display box of `display` px, normalised to it:
/// `[x, y, width, height]` (what [`matte_mapping`] takes).
pub fn part_in_display(rect: RectF64, display: Size) -> [f64; 4] {
    let (dw, dh) = (
        f64::from(display.width.max(1)),
        f64::from(display.height.max(1)),
    );
    [rect.x / dw, rect.y / dh, rect.width / dw, rect.height / dh]
}

/// An adjustment layer's matte in frame space (6D Decision 10): the affine map from a target
/// pixel centre (an accumulation of `target` pixels for a frame of `frame`) to the matte's
/// pixel coordinates, the matte contain-fitted to the frame ([`base_box`] of its size). Pixels
/// outside that box read 0. The matte's pixel aspect is not applied (here or by the worker,
/// which hands over its luma as stored): its pixels are taken as square, as a producer's
/// display-oriented frames are; a matte file with non-square pixels is fitted by its stored
/// size.
pub fn frame_matte_mapping(frame: Resolution, target: Size, matte: Size) -> [f64; 6] {
    let b = base_box(matte, frame, Fit::Contain);
    let (fx, fy) = (
        f64::from(frame.width.max(1)) / f64::from(target.width.max(1)),
        f64::from(frame.height.max(1)) / f64::from(target.height.max(1)),
    );
    let (sx, sy) = (
        f64::from(matte.width.max(1)) / b.width,
        f64::from(matte.height.max(1)) / b.height,
    );
    [sx * fx, 0.0, -b.x * sx, 0.0, sy * fy, -b.y * sy]
}

impl Placement {
    /// Whether no output pixel can be touched.
    pub fn is_empty(&self) -> bool {
        self.bounds[0] >= self.bounds[2] || self.bounds[1] >= self.bounds[3]
    }
}

/// The video ease of a transition at progress `p` (owner decision 2026-11-15): `linear` is
/// `p`; `equalPower` is smoothstep `3p² − 2p³` (true equal power, `√p`, is audio's only: on
/// pixels it brightens the middle of the window). `p` is clamped to 0…1; `s(0) = 0`,
/// `s(½) = ½` and `s(1) = 1` exactly, and `s` never decreases.
pub fn ease(curve: Curve, p: f64) -> f64 {
    let p = p.clamp(0.0, 1.0);
    match curve {
        Curve::Linear => p,
        Curve::EqualPower => p * p * (3.0 - 2.0 * p),
    }
}

/// A side's weight in its transition (spec §5.1 step 8; 6D Decisions 4 and 10, owner decision
/// 2026-11-15): the incoming side `s(p)` ([`ease`]), the outgoing side `1 − s(p)`, so the two
/// always sum to 1. The frame is `(1 − s)·A′ + s·B′` with both sides composited over the same
/// backdrop ([`crate::transition`]). A kind this build does not draw (a pack's, arch D47) is a
/// cut at the window's midpoint until 8H draws it: `s` is 0 before it and 1 from it.
pub fn weight(t: &TransitionState) -> f32 {
    let s = match t.kind.builtin() {
        Some(_) => ease(t.curve, t.progress),
        None if t.progress >= 0.5 => 1.0,
        None => 0.0,
    };
    (match t.role {
        Role::In => s,
        Role::Out => 1.0 - s,
    }) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(curve: Curve, progress: f64, role: Role) -> TransitionState {
        TransitionState {
            id: "tr1".into(),
            kind: TransitionKind::Crossfade.into(),
            curve,
            progress,
            role,
            params: Default::default(),
        }
    }

    /// The two sides sum to 1 under both curves; the ease is smoothstep, exact at 0, ½ and 1,
    /// monotone; out-of-range progress is clamped.
    #[test]
    fn sides_sum_to_one_and_the_ease_is_smoothstep() {
        let mut last = 0.0;
        for k in 0..=200 {
            let p = f64::from(k) / 200.0;
            for c in [Curve::Linear, Curve::EqualPower] {
                let (o, i) = (
                    weight(&state(c, p, Role::Out)),
                    weight(&state(c, p, Role::In)),
                );
                assert!(
                    (f64::from(o) + f64::from(i) - 1.0).abs() < 1e-6,
                    "{c:?} at {p}"
                );
            }
            let s = ease(Curve::EqualPower, p);
            assert!((s - (3.0 * p * p - 2.0 * p * p * p)).abs() < 1e-12);
            assert!(s >= last, "monotone at {p}");
            last = s;
        }
        for c in [Curve::Linear, Curve::EqualPower] {
            assert_eq!(ease(c, 0.0), 0.0);
            assert_eq!(ease(c, 0.5), 0.5);
            assert_eq!(ease(c, 1.0), 1.0);
            assert_eq!(ease(c, -1.0), 0.0);
            assert_eq!(ease(c, 2.0), 1.0);
        }
        assert_eq!(weight(&state(Curve::Linear, 0.25, Role::Out)), 0.75);
        assert_eq!(weight(&state(Curve::EqualPower, 0.25, Role::In)), 0.15625);
    }
}

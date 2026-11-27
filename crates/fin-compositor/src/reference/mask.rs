//! The reference's mask list passes (arch D47, `stages/mask_shape.rs`): `mask.wgsl`'s shape,
//! track and fold entries on the reference's `f32` pictures, from the uniforms Rust built once
//! (a list's matte coverages are the matte stage's own passes, `reference/matte.rs`). Render
//! float rules: scalar `f32`, fixed order, no fused multiply-add, `libm` for `erfc`.

use fin_media::colour::convert::to_linear;

use super::matte::{bilinear, read_at};
use super::mipchain::Image;
use super::stages::{Composites, Pass};
use crate::stages::mask_shape::{
    MIN_HALF, ShapeParams, combine, fold_params, shape_params, track_params,
};
use crate::stages::pass::Bound;

pub(crate) fn pass(step: &Pass<'_>, mattes: &Composites) -> Image {
    match step.pass.shader().expect("a shader pass").entry {
        "fs_mask_shape" => shape(step),
        "fs_mask_track" => track(step, mattes),
        "fs_mask_first" | "fs_mask_fold" => fold(step),
        other => unreachable!("no mask entry {other}"),
    }
}

/// A picture of `step`'s size whose texel `(x, y)` holds `f(x, y)` in every channel.
fn single(step: &Pass<'_>, f: impl Fn(usize, usize) -> f32) -> Image {
    let (w, h) = (step.size.width as usize, step.size.height as usize);
    let mut px = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            px.push([f(x, y); 4]);
        }
    }
    Image {
        width: w,
        height: h,
        px,
    }
}

fn length(x: f32, y: f32) -> f32 {
    (x * x + y * y).sqrt()
}

fn shape(step: &Pass<'_>) -> Image {
    let p = shape_params(&step.pass.uniforms);
    single(step, |x, y| shape_at(&p, x as f32 + 0.5, y as f32 + 0.5))
}

/// `fs_mask_shape`'s coverage at texel centre `(cx, cy)`.
fn shape_at(p: &ShapeParams, cx: f32, cy: f32) -> f32 {
    let [a, b, c, d, e, f] = p.affine;
    let [hx, hy] = p.half;
    let dx = a * cx + b * cy + c - p.center[0];
    let dy = d * cx + e * cy + f - p.center[1];
    let (qx, qy) = (p.cos * dx + p.sin * dy, p.cos * dy - p.sin * dx);
    let mut dist = 3.0e38_f32;
    if hx >= MIN_HALF && hy >= MIN_HALF {
        dist = if p.ellipse {
            let k0 = length(qx / hx, qy / hy);
            let k1 = length(qx / (hx * hx), qy / (hy * hy));
            if k1 > 0.0 {
                k0 * (k0 - 1.0) / k1
            } else {
                -hx.min(hy)
            }
        } else {
            let r = p.radius;
            let (kx, ky) = (qx.abs() - hx + r, qy.abs() - hy + r);
            length(kx.max(0.0), ky.max(0.0)) + kx.max(ky).min(0.0) - r
        };
    }
    dist += p.choke;
    if p.sigma > 0.0 {
        0.5 * libm::erfcf(dist / (p.sigma * std::f32::consts::SQRT_2))
    } else {
        (0.5 - dist).clamp(0.0, 1.0)
    }
}

fn track(step: &Pass<'_>, mattes: &Composites) -> Image {
    let Some(Bound::Track(key)) = step.inputs.first() else {
        unreachable!("the track pass reads a composite");
    };
    let p = track_params(&step.pass.uniforms);
    let Some(m) = mattes.get(*key) else {
        debug_assert!(false, "the walk made {key:?} before its reader");
        return single(step, |_, _| 0.0);
    };
    let (mw, mh) = (m.width as i64, m.height as i64);
    let tap = |i: i64, j: i64| {
        if i < 0 || j < 0 || i >= mw || j >= mh {
            return 0.0;
        }
        let [r, g, b, alpha] = m.px[(j * mw + i) as usize];
        if !p.luma {
            return alpha;
        }
        if alpha <= 0.0 {
            return 0.0;
        }
        let y = 0.2126 * to_linear(r / alpha)
            + 0.7152 * to_linear(g / alpha)
            + 0.0722 * to_linear(b / alpha);
        alpha * y
    };
    let [a, b, c, d, e, f] = p.affine;
    single(step, |x, y| {
        let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
        let mx = a * cx + b * cy + c;
        let my = d * cx + e * cy + f;
        bilinear(mx - 0.5, my - 0.5, tap)
    })
}

fn fold(step: &Pass<'_>) -> Image {
    let p = fold_params(&step.pass.uniforms);
    let Some(Bound::Picture(cov)) = step.inputs.first() else {
        unreachable!("a fold pass reads a coverage");
    };
    let acc = match step.inputs.get(1) {
        Some(Bound::Picture(a)) => Some(*a),
        _ => None,
    };
    let (w, h) = (step.src.width, step.src.height);
    single(step, |x, y| {
        let mut c = read_at(cov, p.sampled, p.domain, (x, y), (w, h)).clamp(0.0, 1.0);
        if p.invert {
            c = 1.0 - c;
        }
        let m = acc.map_or(p.start, |a| a.px[y * w + x][0]);
        combine(p.mode, m, c)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params(ellipse: bool, half: [f32; 2], radius: f32, sigma: f32) -> ShapeParams {
        ShapeParams {
            affine: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            ellipse,
            radius,
            center: [10.0, 10.0],
            half,
            cos: 1.0,
            sin: 0.0,
            choke: 0.0,
            sigma,
        }
    }

    /// Half-sizes below [`MIN_HALF`] cover nothing, finite, even when the uniforms carry them
    /// (an ellipse's `q / h²` overflowed to `inf / inf` there).
    #[test]
    fn a_tiny_half_size_covers_nothing() {
        for ellipse in [true, false] {
            for half in [
                [1e-22_f32, 5.0],
                [5.0, 1e-22],
                [1e-30, 1e-30],
                [0.9e-4, 0.9e-4],
            ] {
                for (radius, sigma) in [(0.0, 0.0), (half[0].min(half[1]), 1.0)] {
                    for (cx, cy) in [(10.0, 10.0), (10.5, 12.5), (0.5, 0.5)] {
                        let v = shape_at(&params(ellipse, half, radius, sigma), cx, cy);
                        assert!(v.is_finite() && v.abs() < 1e-6, "{ellipse} {half:?}: {v}");
                    }
                }
            }
            let v = shape_at(&params(ellipse, [MIN_HALF, 5.0], 0.0, 0.0), 10.0, 10.0);
            assert!(v.is_finite() && v > 0.0, "{ellipse} at the floor: {v}");
        }
    }
}

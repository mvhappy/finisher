//! The reference's matte stage (6D Task 16, Decision 9, `stages/matte.rs`): `matte.wgsl`'s and
//! `choke.wgsl`'s passes (a choke's taps `stride` apart, a min or, for a growing choke, a max)
//! on the premultiplied `f32` picture, from the uniforms Rust built once (the feather's passes
//! are the blur's own, `reference/blur.rs`). Render float rules: scalar `f32`, fixed order, no
//! fused multiply-add.

use super::blur;
use super::mipchain::Image;
use super::stages::Pass;
use crate::stages::matte::{MattePicture, alpha_params, apply_params, choke_pass_taps};
use crate::stages::pass::Bound;

pub(crate) fn pass(step: &Pass<'_>) -> Image {
    match step.pass.shader().expect("a shader pass").entry {
        "fs_matte" => alpha(step),
        "fs_choke_h" => choke(step, true),
        "fs_choke_v" => choke(step, false),
        "fs_blur_h" | "fs_blur_v" => blur::pass(step),
        "fs_matte_apply" => apply(step),
        other => unreachable!("no matte entry {other}"),
    }
}

/// Texel `(x, y)` of `m`, clamped to its edge, range-expanded.
fn luma(m: &MattePicture, limited: bool, x: i64, y: i64) -> f32 {
    let (w, h) = (i64::from(m.size.width), i64::from(m.size.height));
    let i = (y.clamp(0, h - 1) * w + x.clamp(0, w - 1)) as usize;
    let v = f32::from(m.luma[i]);
    if limited {
        ((v - 16.0) / 219.0).clamp(0.0, 1.0)
    } else {
        v / 255.0
    }
}

/// `a + (b − a)·t` along x, then y, of the four texels `get` gives at `q`'s floor and after.
pub(super) fn bilinear(qx: f32, qy: f32, get: impl Fn(i64, i64) -> f32) -> f32 {
    let (x0, y0) = (qx.floor(), qy.floor());
    let (tx, ty) = (qx - x0, qy - y0);
    let (i, j) = (x0 as i64, y0 as i64);
    let (a, b) = (get(i, j), get(i + 1, j));
    let (c, d) = (get(i, j + 1), get(i + 1, j + 1));
    let top = a + (b - a) * tx;
    let bottom = c + (d - c) * tx;
    top + (bottom - top) * ty
}

fn alpha(step: &Pass<'_>) -> Image {
    let Some(Bound::Matte(m)) = step.inputs.first() else {
        unreachable!("the alpha pass reads a matte");
    };
    let p = alpha_params(&step.pass.uniforms);
    let [a, b, c, d, e, f] = p.affine;
    let (mw, mh) = (m.size.width as f32, m.size.height as f32);
    let (w, h) = (step.size.width as usize, step.size.height as usize);
    let mut px = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
            let mx = a * cx + b * cy + c;
            let my = d * cx + e * cy + f;
            let v = if p.outside_zero && (mx < 0.0 || my < 0.0 || mx >= mw || my >= mh) {
                0.0
            } else {
                bilinear(mx - 0.5, my - 0.5, |i, j| luma(m, p.limited, i, j))
            };
            px.push([v; 4]);
        }
    }
    Image {
        width: w,
        height: h,
        px,
    }
}

fn choke(step: &Pass<'_>, horizontal: bool) -> Image {
    let src = step.src;
    let (w, h) = (src.width, src.height);
    let t = choke_pass_taps(&step.pass.uniforms);
    let (n, stride) = (t.taps as usize, t.stride as usize);
    let at = |x: usize, y: usize| src.px[y * w + x];
    let mut px = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let mut acc = at(x, y);
            for i in (1..=n).map(|i| i * stride) {
                let (a, b) = if horizontal {
                    (at(x.saturating_sub(i), y), at((x + i).min(w - 1), y))
                } else {
                    (at(x, y.saturating_sub(i)), at(x, (y + i).min(h - 1)))
                };
                for k in 0..4 {
                    acc[k] = if t.grow {
                        acc[k].max(a[k].max(b[k]))
                    } else {
                        acc[k].min(a[k].min(b[k]))
                    };
                }
            }
            px.push(acc);
        }
    }
    Image {
        width: w,
        height: h,
        px,
    }
}

/// The value of single-value picture `alpha` a pass writing `w × h` texels reads at texel
/// `(x, y)` (as `matte.wgsl`'s `alpha_at` and `mask.wgsl`'s `coverage_at`): a part's domain
/// (`((p + ½) + before)·(1 / 2^k) − ½`), bilinear at the texel centre below the input's size
/// (`(p + ½)·size_m / size − ½`), or its own texel; reads clamped to its edge.
pub(super) fn read_at(
    alpha: &Image,
    sampled: bool,
    domain: Option<([f32; 2], [f32; 2])>,
    (x, y): (usize, usize),
    (w, h): (usize, usize),
) -> f32 {
    let (aw, ah) = (alpha.width as i64, alpha.height as i64);
    let get = |i: i64, j: i64| alpha.px[(j.clamp(0, ah - 1) * aw + i.clamp(0, aw - 1)) as usize][0];
    if let Some(([bx, by], [sx, sy])) = domain {
        let qx = ((x as f32 + 0.5) + bx) * sx - 0.5;
        let qy = ((y as f32 + 0.5) + by) * sy - 0.5;
        bilinear(qx, qy, get)
    } else if sampled {
        let (fw, fh) = (w as f32, h as f32);
        let (faw, fah) = (alpha.width as f32, alpha.height as f32);
        let qx = (x as f32 + 0.5) * faw / fw - 0.5;
        let qy = (y as f32 + 0.5) * fah / fh - 0.5;
        bilinear(qx, qy, get)
    } else {
        alpha.px[y * w + x][0]
    }
}

fn apply(step: &Pass<'_>) -> Image {
    let Some(Bound::Picture(alpha)) = step.inputs.first() else {
        unreachable!("the apply pass reads the alpha picture");
    };
    let p = apply_params(&step.pass.uniforms);
    let src = step.src;
    let (w, h) = (src.width, src.height);
    let mut px = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let a = read_at(alpha, p.sampled, p.domain, (x, y), (w, h));
            let mut m = a.clamp(0.0, 1.0);
            if p.invert {
                m = 1.0 - m;
            }
            px.push(if p.weight_only {
                [m; 4]
            } else {
                src.px[y * w + x].map(|v| v * m)
            });
        }
    }
    Image {
        width: w,
        height: h,
        px,
    }
}

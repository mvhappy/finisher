//! The reference's `lut` stage (6D Decision 7): the arithmetic `stages/lut.rs` defines and
//! `lut.wgsl` runs, in scalar `f32` in the same order, from the pass's uniforms and table.

use super::mipchain::Image;
use super::stages::Pass;
use crate::stages::Lut3d;
use crate::stages::pass::Bound;

/// `c` (straight) through `lut` with the stage's uniforms `u`, before the intensity mix.
fn trilinear(lut: &Lut3d, u: &[f32], c: [f32; 3]) -> [f32; 3] {
    let n = lut.size as usize;
    let top = u[7];
    let mut i = [0usize; 3];
    let mut f = [0f32; 3];
    for k in 0..3 {
        let t = ((c[k] - u[k]) * u[4 + k]).clamp(0.0, top);
        let i0 = t.floor().min(top - 1.0);
        f[k] = t - i0;
        i[k] = i0 as usize;
    }
    let at = |dr: usize, dg: usize, db: usize| {
        lut.table[(i[0] + dr) + (i[1] + dg) * n + (i[2] + db) * n * n]
    };
    let mut out = [0f32; 3];
    for (k, o) in out.iter_mut().enumerate() {
        let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let x00 = lerp(at(0, 0, 0)[k], at(1, 0, 0)[k], f[0]);
        let x10 = lerp(at(0, 1, 0)[k], at(1, 1, 0)[k], f[0]);
        let x01 = lerp(at(0, 0, 1)[k], at(1, 0, 1)[k], f[0]);
        let x11 = lerp(at(0, 1, 1)[k], at(1, 1, 1)[k], f[0]);
        let y0 = lerp(x00, x10, f[1]);
        let y1 = lerp(x01, x11, f[1]);
        *o = lerp(y0, y1, f[2]);
    }
    out
}

pub(crate) fn pass(step: &Pass<'_>) -> Image {
    let Some(Bound::Lut3d(lut)) = step.inputs.first() else {
        unreachable!("the lut stage binds its table")
    };
    let u = &step.pass.uniforms;
    let intensity = u[3];
    let src = step.src;
    let px = src
        .px
        .iter()
        .map(|s| {
            let a = s[3];
            let c = if a > 0.0 {
                [s[0] / a, s[1] / a, s[2] / a]
            } else {
                [0.0; 3]
            };
            let v = trilinear(lut, u, c);
            let o = [0, 1, 2].map(|k| c[k] + (v[k] - c[k]) * intensity);
            [o[0] * a, o[1] * a, o[2] * a, a]
        })
        .collect();
    Image {
        width: src.width,
        height: src.height,
        px,
    }
}

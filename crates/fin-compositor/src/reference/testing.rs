//! The reference twins of the test stages (feature `testing`, `stages/testing.rs`), by shader
//! entry: the same texel arithmetic as `stage_testing*.wgsl`.

use super::mipchain::Image;
use super::stages::Pass;
use crate::stages::pass::Bound;

pub(crate) fn pass(step: &Pass<'_>) -> Image {
    let src = step.src;
    let (w, h) = (step.size.width as usize, step.size.height as usize);
    let entry = step.pass.shader().expect("a shader pass").entry;
    let px = match entry {
        "fs_identity" | "fs_pick" => src.px.clone(),
        "fs_nearest" => {
            debug_assert_eq!(&step.pass.uniforms[..2], &[w as f32, h as f32]);
            let mut px = Vec::with_capacity(w * h);
            for y in 0..h {
                for x in 0..w {
                    px.push(src.px[(y * src.height / h) * src.width + x * src.width / w]);
                }
            }
            px
        }
        "fs_inputs" => {
            let (Bound::Lut3d(lut), Bound::Matte(matte)) = (&step.inputs[0], &step.inputs[1])
            else {
                unreachable!("the inputs stage binds a LUT and a matte")
            };
            let n = lut.size as usize;
            let (mw, mh) = (matte.size.width as usize, matte.size.height as usize);
            let mut px = Vec::with_capacity(w * h);
            for y in 0..h {
                for x in 0..w {
                    let c = lut.table[x % n + (y % n) * n + ((x + y) % n) * n * n];
                    let m = f32::from(matte.luma[(y * mh / h) * mw + x * mw / w]) / 255.0;
                    let s = src.px[y * w + x];
                    px.push([
                        s[0] * c[0] * m,
                        s[1] * c[1] * m,
                        s[2] * c[2] * m,
                        s[3] * 1.0 * m,
                    ]);
                }
            }
            px
        }
        other => unreachable!("no test stage entry {other}"),
    };
    Image {
        width: w,
        height: h,
        px,
    }
}

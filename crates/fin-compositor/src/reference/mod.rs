//! The CPU reference compositor (spec §5.1, §13.2): the oracle every GPU render is compared
//! with, and itself pinned by BLAKE3 hashes (T0). Scalar `f32` in a fixed order, `libm` for
//! transcendentals, the shared `geometry`, `coverage` and `mips` maths and `fin-media`'s colour
//! conversion; nothing else is shared with the GPU path.
//!
//! The accumulation is premultiplied RGBA (6D Decision 4, [`crate::accum`]): the frame starts
//! opaque black (a group transparent), each layer composites with the W3C general formula on
//! its straight colour `Cs` and `αs` = coverage × opacity × the picture's alpha; over the
//! opaque frame that is 6A's `cb·(1 − αs) + αs·B(cb, Cs)` in 6A's operation order. A
//! transition is the pro dissolve ([`crate::transition`]): its two sides are composited over
//! one copy of the accumulation below them, and the two composites mixed by the weights
//! `1 − s` and `s` (`crossfade` display-encoded, `dissolve` in linear light). An adjustment
//! layer runs its effects on a copy of the accumulation and mixes the result back by its
//! opacity (times its mask's weight, its matte contain-fitted to the frame). A layer's mask is
//! the last stage of its chain ([`crate::stages::matte`]). A blended clip's two frames are mixed
//! after ingest, before its chain ([`crate::blend_frames`]). A nested group is drawn into its own
//! transparent accumulation (a level of an explicit stack), then sampled as a premultiplied
//! picture onto its parent's ([`crate::group`]).

mod adjust;
mod blend_frames;
mod blur;
mod colour_adjust;
pub mod feed;
mod group;
mod ingest;
mod layer;
mod lut;
mod mask;
mod matte;
mod mipchain;
mod rgba;
pub mod scale;
mod stages;
#[cfg(feature = "testing")]
mod testing;

use std::convert::Infallible;

use fin_core::eval::FramePlan;
use fin_media::Size;

use self::group::Level;
use self::layer::Source;
use crate::accum::Start;
use crate::output::RenderOutput;
use crate::picture::PictureProvider;
use crate::source::{Draw, walk};
use crate::transition;

/// Renders `plan` at `out` (the plan's resolution scaled to `out`) onto the opaque black frame.
pub fn render(plan: &FramePlan, src: &mut dyn PictureProvider, out: Size) -> RenderOutput {
    render_with(plan, src, out, Start::OpaqueBlack)
}

/// Renders `plan` at `out` from `start`. The output is the premultiplied accumulation as 8-bit
/// RGBA (alpha 255 from the opaque start).
pub fn render_with(
    plan: &FramePlan,
    src: &mut dyn PictureProvider,
    out: Size,
    start: Start,
) -> RenderOutput {
    let (w, h) = (out.width as usize, out.height as usize);
    let mut cur = Level {
        acc: vec![start.texel(); w * h],
        upper: None,
        frame: plan.resolution,
        out,
    };
    // The levels below the innermost open group (6D Decision 11): an explicit stack.
    let mut parents: Vec<Level> = Vec::new();
    // The frame's track matte composites (arch D47), kept for the frame.
    let mut mattes = stages::Composites::new();
    let (skipped, _) = walk(plan, src, out, |d| {
        let (at, frame) = (cur.out, cur.frame);
        match d {
            Draw::Layer(l, pic, chain, onto) => {
                for acc in cur.targets(onto) {
                    let src = Source::Picture(pic);
                    layer::draw(acc, at, frame, l, &src, chain, &mattes);
                }
            }
            Draw::Adjust(a, onto) => {
                for acc in cur.targets(onto) {
                    adjust::draw(acc, at, a, &mattes);
                }
            }
            Draw::Open => cur.upper = Some(cur.acc.clone()),
            Draw::Close(c) => {
                let up = cur
                    .upper
                    .take()
                    .expect("a transition closes after it opens");
                for (lo, up) in cur.acc.iter_mut().zip(up) {
                    *lo = transition::mix(c, *lo, up);
                }
            }
            Draw::Push(g) => group::push(&mut cur, &mut parents, g),
            Draw::Pop(l, g, chain, onto) => {
                group::pop(&mut cur, &mut parents, l, g, chain, onto, &mattes);
            }
            Draw::MatteOpen => group::push_matte(&mut cur, &mut parents),
            Draw::MatteClose(key) => group::pop_matte(&mut cur, &mut parents, key, &mut mattes),
        }
        Ok::<(), Infallible>(())
    })
    .unwrap_or_else(|never| match never {});
    debug_assert!(parents.is_empty(), "every group closed");
    let acc = cur.acc;
    debug_assert!(
        acc.iter().all(|p| p.iter().all(|c| c.is_finite())),
        "the reference produced a non-finite value"
    );
    let mut rgba8 = Vec::with_capacity(w * h * 4);
    for p in &acc {
        for c in p {
            rgba8.push(to_u8(*c));
        }
    }
    RenderOutput {
        size: out,
        rgba8,
        skipped,
    }
}

/// Clamped to 0…1, scaled to 255, rounded half to even.
fn to_u8(c: f32) -> u8 {
    (c.clamp(0.0, 1.0) * 255.0).round_ties_even() as u8
}

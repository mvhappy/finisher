//! The CPU reference compositor (spec §5.1, §13.2): the oracle every GPU render is compared
//! with, and itself pinned by BLAKE3 hashes (T0). Scalar `f32` in a fixed order, `libm` for
//! transcendentals, the shared `geometry`, `coverage` and `mips` maths and `fin-media`'s colour
//! conversion; nothing else is shared with the GPU path.
//!
//! The accumulation is premultiplied RGBA (6D Decision 4, [`crate::accum`]): the frame starts
//! opaque black (a group transparent), each layer composites with the W3C general formula on
//! its straight colour `Cs` and `αs` = coverage × opacity × the picture's alpha; over the
//! opaque frame that is 6A's `cb·(1 − αs) + αs·B(cb, Cs)` in 6A's operation order. A
//! transition's layers are each mixed with the composite below them by their weight
//! ([`crate::placement::weight`]: `curve(p)` incoming, `curve(1 − p)` outgoing): `crossfade` in
//! display-encoded values, `dissolve` in linear light. An adjustment layer runs
//! its effects on a copy of the accumulation and mixes the result back by its weight
//! ([`crate::adjust`]).

mod adjust;
mod blur;
mod colour_adjust;
mod group;
mod ingest;
mod layer;
mod lut;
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

use crate::accum::Start;
use crate::output::RenderOutput;
use crate::picture::PictureProvider;
use crate::source::{Draw, walk};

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
    let mut acc = vec![start.texel(); w * h];
    let skipped = walk(plan, src, out, |d| {
        match d {
            Draw::Layer(l, frame, chain) => {
                layer::draw(&mut acc, out, plan.resolution, l, frame, chain);
            }
            Draw::Adjust(a) => adjust::draw(&mut acc, out, a),
        }
        Ok::<(), Infallible>(())
    })
    .unwrap_or_else(|never| match never {});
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

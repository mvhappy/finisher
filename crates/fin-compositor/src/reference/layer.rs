//! One layer (spec §5.1 steps 4–8): crop, matrix, explicit-level sample of the premultiplied
//! picture, coverage, opacity × the picture's alpha, the blend onto the premultiplied
//! accumulation ([`crate::accum`]), the transition weight.

use fin_core::Resolution;
use fin_core::TransitionKind;
use fin_core::eval::{Layer, Role};
use fin_media::Size;

use super::mipchain::{Image, chain, sample};
use super::{ingest, rgba};
use crate::accum::{composite, mix_encoded, mix_linear, unpremultiply};
use crate::coverage::coverage;
use crate::geometry::transform_point;
use crate::picture::Picture;
use crate::placement::{place, weight};
use crate::stages::StageChain;

/// The picture as premultiplied R′G′B′A at level 0.
fn level0(pic: &Picture) -> Image {
    match pic {
        Picture::Yuv(f) => ingest::ingest(f),
        Picture::Rgba(r) => rgba::ingest(r),
    }
}

/// The levels the layer pass samples and the level it samples them at: the picture's chain at
/// `L`, or, with stages (6D Decision 5), the processed picture's chain at `L − ℓ − δ` (`δ` the
/// chain's level delta: below 0 the processed picture itself is sampled, magnified).
fn levels(pic: &Picture, level: f64, stages: &StageChain) -> (Vec<Image>, f64) {
    if stages.is_empty() {
        return (chain(level0(pic), level), level);
    }
    let at = stages.context.level;
    let mut ingested = chain(level0(pic), f64::from(at));
    debug_assert_eq!(
        ingested.len(),
        at as usize + 1,
        "the processed level exists"
    );
    let (processed, delta) = super::stages::apply(stages, ingested.pop().expect("level 0"));
    let rest = level - f64::from(at) - f64::from(delta);
    (chain(processed, rest), rest)
}

pub(crate) fn draw(
    acc: &mut [[f32; 4]],
    out: Size,
    frame: Resolution,
    l: &Layer,
    pic: &Picture,
    stages: &StageChain,
) {
    let Some(p) = place(l, pic.size(), pic.display(), pic.rotation(), frame, out) else {
        return;
    };
    let (levels, level) = levels(pic, p.level, stages);
    let opacity = l.opacity.clamp(0.0, 1.0) as f32;
    let incoming = l.transition.as_ref().filter(|t| t.role == Role::In);
    let w = out.width as i64;
    let [x0, y0, x1, y1] = p.bounds;
    for y in y0..y1 {
        for x in x0..x1 {
            let centre = [x as f64 + 0.5, y as f64 + 0.5];
            let cov = coverage(&p.quad, centre) as f32;
            if cov == 0.0 {
                continue;
            }
            let [u, v] = transform_point(&p.inverse, centre);
            let s = sample(&levels, level, u, v);
            let cs = [0, 1, 2].map(|k| unpremultiply(s[k], s[3]));
            let a = cov * opacity * s[3];
            let i = (y * w + x) as usize;
            let dst = acc[i];
            let blended = composite(l.blend, dst, cs, a);
            acc[i] = match incoming {
                None => blended,
                Some(t) => {
                    let wt = weight(t.curve, t.progress);
                    match t.kind {
                        TransitionKind::Crossfade => mix_encoded(dst, blended, wt),
                        TransitionKind::Dissolve => mix_linear(dst, blended, wt),
                    }
                }
            };
        }
    }
}

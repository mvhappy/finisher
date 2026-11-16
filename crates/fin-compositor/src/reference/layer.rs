//! One layer (spec §5.1 steps 4–8): crop, matrix, explicit-level sample of the premultiplied
//! picture, coverage, opacity × the picture's alpha, the blend onto the premultiplied
//! accumulation ([`crate::accum`]). A transition's side is drawn plainly onto its own
//! accumulation; the walk mixes the two ([`crate::transition`]). A group's accumulation is
//! sampled the same way, as a premultiplied picture (6D Decision 11, [`crate::group`]).

use fin_core::Resolution;
use fin_core::eval::Layer;
use fin_media::{Rotation, Size};

use super::mipchain::{Image, chain, sample};
use super::{ingest, rgba};
use crate::accum::{composite, unpremultiply};
use crate::coverage::coverage;
use crate::geometry::transform_point;
use crate::picture::Picture;
use crate::placement::place;
use crate::stages::StageChain;

/// What a layer samples: a provider's picture, or a group's accumulation (6D Decision 11).
pub(crate) enum Source<'a, 'p> {
    Picture(&'a Picture<'p>),
    /// Already premultiplied R′G′B′A at its target's size, shown at `display`.
    Group(&'a Image, Size),
}

impl Source<'_, '_> {
    /// The source as premultiplied R′G′B′A at level 0.
    fn level0(&self) -> Image {
        match self {
            Source::Picture(Picture::Yuv(f)) => ingest::ingest(f),
            Source::Picture(Picture::Rgba(r)) => rgba::ingest(r),
            Source::Group(image, _) => (*image).clone(),
        }
    }

    fn size(&self) -> Size {
        match self {
            Source::Picture(p) => p.size(),
            Source::Group(image, _) => Size::new(image.width as u32, image.height as u32),
        }
    }

    fn display(&self) -> Size {
        match self {
            Source::Picture(p) => p.display(),
            Source::Group(_, display) => *display,
        }
    }

    fn rotation(&self) -> Rotation {
        match self {
            Source::Picture(p) => p.rotation(),
            Source::Group(..) => Rotation::R0,
        }
    }
}

/// The levels the layer pass samples and the level it samples them at: the picture's chain at
/// `L`, or, with stages (6D Decision 5), the processed picture's chain at `L − ℓ − δ` (`δ` the
/// chain's level delta: below 0 the processed picture itself is sampled, magnified).
fn levels(src: &Source, level: f64, stages: &StageChain) -> (Vec<Image>, f64) {
    if stages.is_empty() {
        return (chain(src.level0(), level), level);
    }
    let at = stages.context.level;
    let mut ingested = chain(src.level0(), f64::from(at));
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
    src: &Source,
    stages: &StageChain,
) {
    let Some(p) = place(l, src.size(), src.display(), src.rotation(), frame, out) else {
        return;
    };
    let (levels, level) = levels(src, p.level, stages);
    let opacity = l.opacity.clamp(0.0, 1.0) as f32;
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
            acc[i] = composite(l.blend, acc[i], cs, a);
        }
    }
}

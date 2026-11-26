//! The bounds walk of a `COLR` glyph (module docs of [`super`], "Box").

use skrifa::color::CompositeMode;
use skrifa::instance::Location;
use skrifa::raw::types::BoundingBox;
use skrifa::{FontRef, GlyphId};

use super::walk::{Brush, Canvas};
use super::{Affine, box_path, intersect, outline, path_bounds};

/// The bounds walk (module docs, "Box").
pub(super) struct Bounds<'a, 'l> {
    pub(super) font: FontRef<'a>,
    pub(super) location: &'l Location,
    pub(super) transforms: Vec<Affine>,
    /// Each open clip's box (absolute output px), each within the one before; `None`: empty.
    pub(super) clips: Vec<Option<[f32; 4]>>,
    pub(super) out: Option<[f32; 4]>,
    /// A fill with no clip around it (unbounded: the spec draws nothing for such a glyph), a
    /// clip whose coordinates are not finite, or clips decoding more than
    /// [`MAX_POINTS`](super::paint::MAX_POINTS) outline points.
    pub(super) refused: bool,
    /// The painting's pixel work, reckoned in weighted units (`paint::weight`): each fill's
    /// and clip's box, and the layers (each a pass over the image, known only at the end).
    pub(super) work: f64,
    pub(super) layers: usize,
    pub(super) points: usize,
    /// Layers open now, and the most open at once.
    pub(super) open: usize,
    pub(super) peak_layers: usize,
    /// The bytes each open clip's plane holds (4 B a pixel of its box), and the most the clips
    /// held at once (with the 1 B a pixel mask of the one being made).
    pub(super) clip_bytes: Vec<f64>,
    pub(super) peak_clip: f64,
}

/// The area of a pixel box (whole pixels covering it).
fn area(b: [f32; 4]) -> f64 {
    let (w, h) = (
        (b[2].ceil() - b[0].floor()).max(0.0),
        (b[3].ceil() - b[1].floor()).max(0.0),
    );
    f64::from(w) * f64::from(h)
}

impl Bounds<'_, '_> {
    fn m(&self) -> Affine {
        *self.transforms.last().expect("the base transform")
    }

    fn clip(&mut self, b: Option<[f32; 4]>) {
        if b.is_some_and(|b| b.iter().any(|v| !v.is_finite())) {
            self.refused = true;
        }
        let next = match (self.clips.last().copied(), b) {
            (Some(None), _) | (_, None) => None,
            (Some(Some(o)), Some(b)) => Some(intersect(Some(o), b)),
            (None, Some(b)) => Some(b),
        };
        let a = next.map_or(0.0, area);
        self.work += a * super::paint::W_CLIP;
        let held: f64 = self.clip_bytes.iter().sum();
        self.peak_clip = self.peak_clip.max(held + 5.0 * a);
        self.clip_bytes.push(4.0 * a);
        self.clips.push(next);
    }
}

impl Canvas for Bounds<'_, '_> {
    fn push_transform(&mut self, t: Affine) {
        let m = self.m().then(&t);
        self.transforms.push(m);
    }
    fn pop_transform(&mut self) {
        if self.transforms.len() > 1 {
            self.transforms.pop();
        }
    }
    fn push_clip_glyph(&mut self, gid: GlyphId) {
        let m = self.m();
        let path = outline(&self.font, self.location, gid, &m);
        self.points = self
            .points
            .saturating_add(path.as_ref().map_or(0, Vec::len));
        if self.points > super::paint::MAX_POINTS {
            self.refused = true;
        }
        self.clip(path.and_then(|p| path_bounds(&p)));
    }
    fn push_clip_box(&mut self, clip_box: BoundingBox<f32>) {
        let b = path_bounds(&box_path(&clip_box, &self.m()));
        self.clip(b);
    }
    fn pop_clip(&mut self) {
        self.clips.pop();
        self.clip_bytes.pop();
    }
    fn fill(&mut self, brush: &Brush) {
        match self.clips.last().copied() {
            None => self.refused = true,
            Some(Some(b)) if b[2] > b[0] && b[3] > b[1] => {
                self.work += area(b) * super::paint::weight(brush);
                let u = self.out.get_or_insert(b);
                *u = [
                    u[0].min(b[0]),
                    u[1].min(b[1]),
                    u[2].max(b[2]),
                    u[3].max(b[3]),
                ];
            }
            Some(_) => {}
        }
    }
    fn push_layer(&mut self, _mode: CompositeMode) {
        self.layers += 1;
        self.open += 1;
        self.peak_layers = self.peak_layers.max(self.open);
    }
    fn pop_layer(&mut self) {
        self.open = self.open.saturating_sub(1);
    }
}

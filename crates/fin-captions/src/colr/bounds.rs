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
    /// A fill with no clip around it (unbounded: the spec draws nothing for such a glyph), or
    /// a clip whose coordinates are not finite.
    pub(super) refused: bool,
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
        let b = outline(&self.font, self.location, gid, &m).and_then(|p| path_bounds(&p));
        self.clip(b);
    }
    fn push_clip_box(&mut self, clip_box: BoundingBox<f32>) {
        let b = path_bounds(&box_path(&clip_box, &self.m()));
        self.clip(b);
    }
    fn pop_clip(&mut self) {
        self.clips.pop();
    }
    fn fill(&mut self, _brush: &Brush) {
        match self.clips.last().copied() {
            None => self.refused = true,
            Some(Some(b)) if b[2] > b[0] && b[3] > b[1] => {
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
    fn push_layer(&mut self, _mode: CompositeMode) {}
    fn pop_layer(&mut self) {}
}

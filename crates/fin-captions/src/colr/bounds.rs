//! The bounds walk of a `COLR` glyph (module docs of [`super`], "Box").

use skrifa::color::{Brush, ColorPainter, CompositeMode, Transform};
use skrifa::instance::Location;
use skrifa::raw::types::BoundingBox;
use skrifa::{FontRef, GlyphId};

use super::{Affine, box_path, intersect, outline, path_bounds};

/// The bounds walk (module docs, "Box").
pub(super) struct Bounds<'a, 'l> {
    pub(super) font: FontRef<'a>,
    pub(super) location: &'l Location,
    pub(super) transforms: Vec<Affine>,
    /// Each open clip's box (absolute output px), each within the one before.
    pub(super) clips: Vec<Option<[f32; 4]>>,
    pub(super) out: Option<[f32; 4]>,
}

impl Bounds<'_, '_> {
    fn m(&self) -> Affine {
        *self.transforms.last().expect("the base transform")
    }

    fn clip(&mut self, b: Option<[f32; 4]>) {
        let outer = self.clips.last().copied();
        let next = match (outer, b) {
            (Some(None), _) | (_, None) => None,
            (Some(Some(o)), Some(b)) => Some(intersect(Some(o), b)),
            (None, Some(b)) => Some(b),
        };
        self.clips.push(next);
    }
}

impl ColorPainter for Bounds<'_, '_> {
    fn push_transform(&mut self, t: Transform) {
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
    fn fill(&mut self, _brush: Brush<'_>) {
        // A fill with no clip has no box (module docs); an empty clip none either.
        if let Some(Some(b)) = self.clips.last().copied()
            && b[2] > b[0]
            && b[3] > b[1]
        {
            let u = self.out.get_or_insert(b);
            *u = [
                u[0].min(b[0]),
                u[1].min(b[1]),
                u[2].max(b[2]),
                u[3].max(b[3]),
            ];
        }
    }
    fn push_layer(&mut self, _mode: CompositeMode) {}
}

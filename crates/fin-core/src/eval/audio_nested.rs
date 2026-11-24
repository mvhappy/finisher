//! A nested item's own audio over what it sounds (audit RENDER-1): its track gain, its
//! `audio.gain` and `audio.pan` (keyframed; only number keyframes count), its fades and its
//! crossfade sides, composed onto each item of its timeline's plan once that plan is moved onto
//! this timeline. The rules, exact at every nesting depth (each level composes onto the result
//! of the levels inside it):
//!
//! - **Pieces.** Each gain segment is split at the nested item's gain keyframes and at its shape
//!   windows' edges, each pan segment at its pan keyframes. A piece keeps its segment's values;
//!   its `u`, its shapes' `p` and its terms' `u` are the segment's, remapped linearly to the
//!   piece (the segment's progress at the piece's ends, [`GainSegment::within`]), so the piece
//!   reads the same curve.
//! - **Gain** adds in dB: the track gain and a constant piece of the nested item's gain are
//!   added to the segment's `db` (as the track gain always was); a varying piece is appended to
//!   `add` as a [`CurveTerm`] (exact: one `interp`/`u` cannot hold two eased curves).
//! - **Shapes** multiply: the nested item's fades and crossfade sides, built as a clip's are
//!   (from its own edges, dropped on a side with a crossfade), follow the segment's own shapes.
//! - **Pan** adds: the nested item's pan is added to its contents' (constant pieces folded,
//!   varying ones terms) and the mixer clamps the sum to `[−1, 1]` once. This is a defined rule,
//!   not a stereo bus: a bus would balance its already-panned mix (a mono source panned inside
//!   would then follow the stereo law), which the plan does not model; a sum keeps one pan law
//!   per source and composes at any depth (the clamp comes last).
//! - **Effects:** the nested item's own effects are not in the plan (see `eval::audio`); its
//!   contents' effects are only moved in time.

use crate::error::CoreError;
use crate::eval::audio::{
    AudioItem, CurveTerm, GainSegment, PanSegment, Shape, ShapeWindow, shape_windows, shapes_over,
};
use crate::eval::interp::progress;
use crate::eval::segments::{NumberCurve, Piece, breakpoints};
use crate::eval::transition::Window;
use crate::model::{Item, Track};
use crate::time::Rational;

/// The nested item's own curves and shape windows, on this timeline.
pub(super) struct Outer {
    track_gain: f64,
    gain: NumberCurve,
    pan: NumberCurve,
    shapes: Vec<ShapeWindow>,
}

impl Outer {
    pub fn new(
        track: &Track,
        item: &Item,
        into: Option<&Window>,
        out: Option<&Window>,
    ) -> Result<Outer, CoreError> {
        let params = item.common.audio.clone().unwrap_or_default();
        let kfs = |path: &str| {
            item.common
                .keyframes
                .get(path)
                .map_or(&[][..], Vec::as_slice)
        };
        Ok(Outer {
            track_gain: track.gain,
            gain: NumberCurve::new(kfs("audio.gain"), params.gain, item.start)?,
            pan: NumberCurve::new(kfs("audio.pan"), params.pan, item.start)?,
            shapes: shape_windows(&params, item, into, out)?,
        })
    }

    /// Composes the nested item's curves onto `x`, already moved onto this timeline.
    pub fn apply(&self, x: &mut AudioItem) {
        let edges: Vec<Rational> = (self.gain.cuts().iter().copied())
            .chain(self.shapes.iter().flat_map(|s| [s.start, s.end]))
            .collect();
        let mut gain = Vec::with_capacity(x.gain.len());
        for s in &x.gain {
            for w in breakpoints(s.from, s.to, edges.iter().copied()).windows(2) {
                let (p, q) = (w[0], w[1]);
                let mut piece = s.within(p, q);
                compose(
                    &mut piece.db,
                    &mut piece.add,
                    self.gain.piece(p, q),
                    self.track_gain,
                );
                piece.shapes.extend(shapes_over(&self.shapes, p, q));
                gain.push(piece);
            }
        }
        x.gain = gain;
        let mut pan = Vec::with_capacity(x.pan.len());
        for s in &x.pan {
            for w in breakpoints(s.from, s.to, self.pan.cuts().iter().copied()).windows(2) {
                let (p, q) = (w[0], w[1]);
                let mut piece = s.within(p, q);
                compose(&mut piece.pan, &mut piece.add, self.pan.piece(p, q), 0.0);
                pan.push(piece);
            }
        }
        x.pan = pan;
    }
}

impl GainSegment {
    /// The segment's piece over `[p, q)` (within its own `[from, to)`), reading the same
    /// curve: its `u`, its shapes' `p` and its terms' `u` remapped linearly to the piece.
    pub fn within(&self, p: Rational, q: Rational) -> GainSegment {
        let at = remap_at(self.from, self.to, p, q);
        GainSegment {
            from: p,
            to: q,
            db: self.db,
            interp: self.interp,
            u: at(self.u),
            shapes: (self.shapes.iter())
                .map(|sh| Shape {
                    p: at(sh.p),
                    ..sh.clone()
                })
                .collect(),
            add: terms_at(&self.add, &at),
        }
    }
}

impl PanSegment {
    /// The segment's piece over `[p, q)`, read like [`GainSegment::within`].
    pub fn within(&self, p: Rational, q: Rational) -> PanSegment {
        let at = remap_at(self.from, self.to, p, q);
        PanSegment {
            from: p,
            to: q,
            pan: self.pan,
            interp: self.interp,
            u: at(self.u),
            add: terms_at(&self.add, &at),
        }
    }
}

/// The remap of a `[from, to)` segment's ranges to its piece `[p, q)`: a range `r` read at the
/// segment's progress becomes `[lerp(r, x(p)), lerp(r, x(q))]` (unchanged for the whole
/// segment).
fn remap_at(
    from: Rational,
    to: Rational,
    p: Rational,
    q: Rational,
) -> impl Fn([f64; 2]) -> [f64; 2] {
    let x = [progress(from, to, p), progress(from, to, q)];
    let whole = p == from && q == to;
    move |r: [f64; 2]| {
        if whole {
            return r;
        }
        x.map(|x| (1.0 - x) * r[0] + x * r[1])
    }
}

fn terms_at(terms: &[CurveTerm], at: &impl Fn([f64; 2]) -> [f64; 2]) -> Vec<CurveTerm> {
    terms
        .iter()
        .map(|t| CurveTerm {
            v: t.v,
            interp: t.interp,
            u: at(t.u),
        })
        .collect()
}

/// Adds `piece` (and `constant`) to a segment's value `v`: folded when the piece is constant,
/// else appended to `add`.
fn compose(v: &mut [f64; 2], add: &mut Vec<CurveTerm>, piece: Piece, constant: f64) {
    if piece.v[0] == piece.v[1] {
        let c = piece.v[0] + constant;
        *v = [v[0] + c, v[1] + c];
    } else {
        *v = [v[0] + constant, v[1] + constant];
        add.push(CurveTerm {
            v: piece.v,
            interp: piece.interp,
            u: piece.u,
        });
    }
}

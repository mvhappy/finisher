//! The mask list stage (arch D47, #314; plan arch-vocabularies Task 6 point 3, Task 7): one
//! definition both compositors take a layer's (or an adjustment layer's) masks from when its
//! plan has a mask list. The legacy `mask` (if any) is the first coverage, then each enabled
//! entry in list order:
//!
//! - a `matte` entry's coverage is the matte stage's alpha, choke and feather passes
//!   ([`super::matte::coverage`]) on its matte; a `shape` entry's the analytic pass and a
//!   `track` entry's the composite's alpha or luma, choked and feathered
//!   ([`super::mask_shape`]);
//! - each is folded into the single-value accumulator `m` by one pass (`fs_mask_first`, then
//!   `fs_mask_fold`): `m` starts at 1 (0 when the first mask adds), `intersect` takes `m·c`,
//!   `subtract` `m·(1 − c)`, `add` `m + c − m·c`, each `c` clamped and inverted first;
//! - the matte stage's apply pass then multiplies the stage's input by `m` (an adjustment
//!   layer's writes `m` itself, the weight its mix multiplies), where the legacy mask's stage
//!   would: after the effects, before crop and coverage.
//!
//! An entry its source cannot give (a missing matte, a track matte not made, a source kind
//! this build does not know) is left out of the fold with its issue on the drawn layer; when
//! none is left the layer is drawn unmasked. One matte alone is the legacy mask exactly (the
//! reference's bytes, `fold(1, c) = c`). More than [`MAX_MASKS`] entries are not folded at all:
//! `MEDIA_LIMIT {limit: masks}`, the legacy mask alone applied.

use fin_core::Resolution;
use fin_core::eval::{Layer, MaskLayerPlan, MaskSourcePlan};
use fin_core::model::MaskMode;
use fin_media::Size;
use serde_json::json;

use super::mask_shape::{self, BoxMap, FIRST, FOLD, Read, Shape};
use super::matte::{self, Coverage, Edge, Sampling};
use super::pass::{PassInput, StageInput, StagePass, level_size};
use super::{ChainIssue, Part, Resources, Stage, StageContext, StageKind};
use crate::geometry::orientation;
use crate::picture::not_yet;
use crate::placement::{frame_matte_mapping, matte_mapping};
use crate::source::LayerIssue;

/// The most enabled masks an item's list folds (arch D47 point 3 of Task 7): fin-core's, which
/// an export preflight's range facts count against too.
pub const MAX_MASKS: usize = fin_core::eval::range::MAX_MASKS;

/// Where the stage runs: on a layer's picture in its source space, or on an adjustment layer's
/// accumulation (`frame` timeline px at `target` px), where the masks are in frame space.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Space {
    Layer,
    Frame { frame: Resolution, target: Size },
}

/// `l`'s mask list when it has one the stage folds; past [`MAX_MASKS`] entries `None`, with
/// `MEDIA_LIMIT {limit: masks}` added to `issues`.
pub(crate) fn list<'a>(l: &'a Layer, issues: &mut Vec<ChainIssue>) -> Option<&'a [MaskLayerPlan]> {
    if l.masks.is_empty() {
        return None;
    }
    if l.masks.len() > MAX_MASKS {
        issues.push(ChainIssue {
            part: Part::MaskList,
            issue: LayerIssue {
                code: "MEDIA_LIMIT".into(),
                details: json!({ "limit": "masks", "count": l.masks.len(), "max": MAX_MASKS }),
            },
        });
        return None;
    }
    Some(&l.masks)
}

fn entry_part(e: &MaskLayerPlan) -> Part {
    Part::MaskEntry {
        id: e.id.clone(),
        kind: None,
    }
}

/// The mask list stage of `l` (its legacy mask first, then `list`) on an input built for `c`
/// in `space`, `None` when no mask gives a coverage; and the parts it left out or that a
/// track matte's layers left out.
pub(crate) fn build(
    l: &Layer,
    list: &[MaskLayerPlan],
    c: &StageContext,
    res: &Resources,
    space: Space,
) -> (Option<Stage>, Vec<ChainIssue>) {
    let mut issues = Vec::new();
    let mut f = Fold::default();
    let input = level_size(c.processed, c.input_level);
    let sampling = |m: Size| match space {
        Space::Layer => Sampling {
            affine: matte_mapping(c.rotation, input, m, c.part),
            outside_zero: false,
        },
        Space::Frame { frame, target } => Sampling {
            affine: frame_matte_mapping(frame, target, m),
            outside_zero: true,
        },
    };
    if let Some(m) = &l.mask {
        match res.matte() {
            Ok(matte) => {
                let edge = Edge {
                    choke: m.choke,
                    feather: m.feather,
                };
                let cov = matte::coverage(edge, &matte, sampling(matte.size), c);
                f.push(cov, m.invert, MaskMode::Intersect);
            }
            Err(issue) => issues.push(ChainIssue {
                part: Part::Mask {
                    matte: m.matte.clone(),
                },
                issue,
            }),
        }
    }
    for e in list {
        let edge = Edge {
            choke: e.choke,
            feather: e.feather,
        };
        let cov = match &e.source {
            MaskSourcePlan::Matte { .. } => match res.entry_matte(&e.id) {
                Ok(m) => matte::coverage(edge, &m, sampling(m.size), c),
                Err(issue) => {
                    issues.push(ChainIssue {
                        part: entry_part(e),
                        issue,
                    });
                    continue;
                }
            },
            MaskSourcePlan::Shape {
                shape,
                center,
                size,
                rotation,
                radius,
            } => {
                let s = Shape {
                    kind: *shape,
                    center: *center,
                    size: *size,
                    rotation: *rotation,
                    radius: *radius,
                };
                let Some(b) = box_map(space, c, input) else {
                    issues.push(unplaced(e));
                    continue;
                };
                Coverage {
                    passes: vec![mask_shape::shape_pass(&s, e.choke, e.feather, &b)],
                    sampled: false,
                    at: [0.0; 5],
                }
            }
            MaskSourcePlan::Track { track, channel } => match res.track(track) {
                Ok((key, notes)) => {
                    issues.extend(notes.into_iter().map(|issue| ChainIssue {
                        part: entry_part(e),
                        issue,
                    }));
                    let Some(affine) = track_map(space, c, input) else {
                        issues.push(unplaced(e));
                        continue;
                    };
                    let first = mask_shape::track_pass(key, *channel, affine);
                    matte::filtered(first, edge, c)
                }
                Err(issue) => {
                    issues.push(ChainIssue {
                        part: entry_part(e),
                        issue,
                    });
                    continue;
                }
            },
            MaskSourcePlan::Unknown { name } => {
                issues.push(ChainIssue {
                    part: Part::MaskEntry {
                        id: e.id.clone(),
                        kind: Some(name.clone()),
                    },
                    issue: not_yet(),
                });
                continue;
            }
        };
        f.push(cov, e.invert, e.mode);
    }
    if f.last.is_none() {
        return (None, issues);
    }
    let mut passes = f.passes;
    passes.push(matte::apply(
        false,
        false,
        [0.0; 5],
        matches!(space, Space::Frame { .. }),
    ));
    let stage = Stage {
        kind: StageKind::MaskList,
        passes,
    };
    (Some(stage), issues)
}

/// An entry left out because its layer has no placement to draw a shape or read a track matte
/// through. A layer's mask stage always has one (its context is built from it), so this is a
/// bug: debug builds stop, release ones draw the layer without the entry and report it.
fn unplaced(e: &MaskLayerPlan) -> ChainIssue {
    debug_assert!(false, "mask {} without the layer's placement", e.id);
    ChainIssue {
        part: entry_part(e),
        issue: not_yet(),
    }
}

/// The stage's passes so far and the index of the last fold's.
#[derive(Default)]
struct Fold {
    passes: Vec<StagePass>,
    last: Option<usize>,
}

impl Fold {
    /// `cov`'s passes, then the pass folding it (clamped, inverted when asked) by `mode`.
    fn push(&mut self, cov: Coverage, invert: bool, mode: MaskMode) {
        let read = Read {
            sampled: cov.sampled,
            at: cov.at,
        };
        self.passes.extend(cov.passes);
        let c = self.passes.len() - 1;
        let start = if mode == MaskMode::Add { 0.0 } else { 1.0 };
        let u = mask_shape::fold_uniforms(invert, read, mode, start);
        let pass = match self.last {
            None => StagePass::new(FIRST, u).with(StageInput::Picture(PassInput::Pass(c))),
            Some(acc) => StagePass::new(FOLD, u)
                .with(StageInput::Picture(PassInput::Pass(c)))
                .with(StageInput::Picture(PassInput::Pass(acc))),
        };
        self.passes
            .push(pass.reading(PassInput::StageInput).single());
        self.last = Some(self.passes.len() - 1);
    }
}

/// The map from the input's texel centres to the display box in timeline px, and the box's
/// size: for a layer through its frame matrix (the box spans the matrix's display-axis
/// columns, a part's box its part's columns over the part's share of it); an adjustment
/// layer's box is the frame. `None` for a layer without its placement.
fn box_map(space: Space, c: &StageContext, input: Size) -> Option<BoxMap> {
    match space {
        Space::Layer => {
            let m = c.frame?.matrix;
            let len = |a: f64, b: f64| (a * a + b * b).sqrt();
            let (lu, lv) = (len(m[0], m[3]), len(m[1], m[4]));
            // The display axes: a quarter turn swaps the coded ones.
            let o = orientation(c.rotation);
            let (dw, dh) = if o[0] == 0.0 { (lv, lu) } else { (lu, lv) };
            let [_, _, pw, ph] = c.part.unwrap_or([0.0, 0.0, 1.0, 1.0]);
            let size = [dw / pw, dh / ph];
            let normalised = matte_mapping(c.rotation, input, Size::new(1, 1), c.part);
            Some(BoxMap {
                affine: mask_shape::box_affine(normalised, size),
                size,
            })
        }
        Space::Frame { frame, target } => {
            let (fw, fh) = (f64::from(frame.width), f64::from(frame.height));
            let sx = fw / f64::from(target.width.max(1));
            let sy = fh / f64::from(target.height.max(1));
            Some(BoxMap {
                affine: [sx, 0.0, 0.0, 0.0, sy, 0.0],
                size: [fw, fh],
            })
        }
    }
}

/// The map from the input's texel centres to its instance's composite px: through the layer's
/// placement, or (an adjustment layer's accumulation) the identity.
fn track_map(space: Space, c: &StageContext, input: Size) -> Option<[f64; 6]> {
    match space {
        Space::Layer => {
            let f = c.frame?;
            Some(mask_shape::out_affine(f.matrix, f.out, input))
        }
        Space::Frame { .. } => Some([1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
    }
}

/// An adjustment layer's mask list weight chain (6D Decision 10 with the list): the stage over
/// its accumulation, `None` when no mask gives a coverage.
pub(crate) fn frame_weight(
    l: &Layer,
    list: &[MaskLayerPlan],
    frame: Resolution,
    target: Size,
    res: &Resources,
) -> (Option<super::StageChain>, Vec<ChainIssue>) {
    let context = crate::adjust::context(frame, target);
    let (stage, issues) = build(l, list, &context, res, Space::Frame { frame, target });
    let chain = stage.map(|s| super::StageChain {
        stages: vec![s],
        context,
    });
    (chain, issues)
}

#[cfg(test)]
mod tests {
    use super::*;
    use fin_media::Rotation;

    /// A quarter turn swaps the box's axes: a 40 × 20 display box of a 20 × 40 coded picture.
    #[test]
    fn box_follows_the_display_axes() {
        let c = StageContext {
            level: 0,
            processed: Size::new(20, 40),
            axis_scale: [1.0, 1.0],
            input_level: 0,
            rotation: Rotation::R90,
            part: None,
            // Coded (u, v) at display (1 − v, u) over a 40 × 20 box at the origin.
            frame: Some(super::super::FrameMap {
                matrix: [0.0, -40.0, 40.0, 20.0, 0.0, 0.0],
                out: [1.0, 1.0],
            }),
        };
        let b = box_map(Space::Layer, &c, Size::new(20, 40)).unwrap();
        assert_eq!(b.size, [40.0, 20.0]);
    }
}

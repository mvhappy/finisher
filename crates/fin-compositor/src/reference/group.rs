//! Nested groups in the reference (6D Decision 11, [`crate::group`]): each open group is a
//! level of an explicit stack, its own premultiplied `f32` accumulation (and a transition's
//! upper one) started transparent at the group's size; closing it samples that accumulation
//! as a premultiplied picture through the layer pass onto its parent's.

use fin_core::Resolution;
use fin_core::eval::Layer;
use fin_media::Size;

use super::layer::{self, Source};
use super::mipchain::Image;
use super::stages::Composites;
use crate::group::Group;
use crate::stages::StageChain;
use crate::transition::Onto;

/// One accumulation the walk draws onto: the frame's or an open group's.
pub(crate) struct Level {
    pub acc: Vec<[f32; 4]>,
    /// The upper side's accumulation while a transition is open.
    pub upper: Option<Vec<[f32; 4]>>,
    pub frame: Resolution,
    pub out: Size,
}

impl Level {
    /// The accumulations a layer draws onto: this level's, the open transition's upper one,
    /// or both.
    pub(crate) fn targets(&mut self, onto: Onto) -> Vec<&mut [[f32; 4]]> {
        match (onto, self.upper.as_deref_mut()) {
            (Onto::Upper, Some(up)) => vec![up],
            (Onto::All, Some(up)) => vec![&mut self.acc, up],
            _ => vec![&mut self.acc],
        }
    }
}

/// Opens `g`: a transparent accumulation of its size is current, `cur` kept on `parents`.
pub(crate) fn push(cur: &mut Level, parents: &mut Vec<Level>, g: &Group) {
    let n = g.size.width as usize * g.size.height as usize;
    let level = Level {
        acc: vec![[0.0; 4]; n],
        upper: None,
        frame: g.frame,
        out: g.size,
    };
    parents.push(std::mem::replace(cur, level));
}

/// Opens a track matte's composite (arch D47): a transparent accumulation of the current one's
/// size and frame is current, `cur` kept on `parents`.
pub(crate) fn push_matte(cur: &mut Level, parents: &mut Vec<Level>) {
    let level = Level {
        acc: vec![[0.0; 4]; cur.acc.len()],
        upper: None,
        frame: cur.frame,
        out: cur.out,
    };
    parents.push(std::mem::replace(cur, level));
}

/// Closes the current track matte's composite: kept in `mattes` under `key`, the parent
/// current again.
pub(crate) fn pop_matte(
    cur: &mut Level,
    parents: &mut Vec<Level>,
    key: &crate::MatteKey,
    mattes: &mut Composites,
) {
    let parent = parents.pop().expect("a composite closes after it opens");
    let done = std::mem::replace(cur, parent);
    let image = Image {
        width: done.out.width as usize,
        height: done.out.height as usize,
        px: done.acc,
    };
    mattes.insert(key.clone(), image);
}

/// Closes the current group, drawn as layer `l` with `chain` onto its parent's accumulations
/// `onto` names (`None`: dropped undrawn, its draw refused); the parent is current again.
pub(crate) fn pop(
    cur: &mut Level,
    parents: &mut Vec<Level>,
    l: &Layer,
    g: &Group,
    chain: &StageChain,
    onto: Option<Onto>,
    mattes: &Composites,
) {
    let parent = parents.pop().expect("a group closes after it opens");
    let done = std::mem::replace(cur, parent);
    debug_assert!(
        done.upper.is_none(),
        "a group's transitions close inside it"
    );
    let image = Image {
        width: g.size.width as usize,
        height: g.size.height as usize,
        px: done.acc,
    };
    let Some(onto) = onto else {
        return;
    };
    let (out, frame) = (cur.out, cur.frame);
    for acc in cur.targets(onto) {
        let src = Source::Group(&image, g.display);
        layer::draw(acc, out, frame, l, &src, chain, mattes);
    }
}

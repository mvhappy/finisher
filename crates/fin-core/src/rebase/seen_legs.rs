//! Where a placing op lands, read in its own frame for the seen-rev judgment (`seen_judge`,
//! D41): the span each position covers ([`spans`]), the legs of a linked move's other members
//! ([`legs`]), the link groups a put-back brings its items back into ([`groups`]), and an op's
//! own shift starts read back to its input frame ([`unshift`]).

use std::collections::BTreeMap;

use crate::apply::{Applier, ApplyEnv, ApplyMode};
use crate::error::CoreError;
use crate::ids::MemIds;
use crate::model::{Item, Project};
use crate::ops::util::find_item;
use crate::ops::{DeleteMode, InsertMode, Op};
use crate::time::Rational;
use crate::tx::{Shift, Tx};

use super::map::{Assoc, StepMap};

/// A placing op's landing, in its own frame.
#[derive(Debug, Clone, Default)]
pub(super) struct Leg {
    /// Per position it names (`Op::positions_mut` order), the span that position covers
    /// ([`spans`]).
    pub spans: Vec<Option<Rational>>,
    /// A linked move's other members: each one's track, where it lands and, for an overwrite,
    /// the span it covers there.
    pub members: Vec<(String, Rational, Option<Rational>)>,
}

/// Per position an op names (`Op::positions_mut` order), the length it covers without moving
/// what lies there: an overwrite insert's or move's (the moved item's length in `frame`, the
/// op's own frame, where `bound` names the placeholders our earlier ops bound), a lift
/// restore's, a closed range's `from` (`to − from`: it reads every item in the range; its `to`
/// covers nothing). `None` for a ripple (what lies there moves on); empty for an op with no
/// position.
pub(super) fn spans(
    op: &Op,
    frame: &Project,
    bound: &BTreeMap<String, String>,
) -> Vec<Option<Rational>> {
    match op {
        Op::ItemInsert(i) => vec![(i.mode == InsertMode::Overwrite).then_some(i.duration)],
        Op::ItemMove(m) => {
            let over = m.mode == InsertMode::Overwrite;
            vec![
                over.then(|| moved(frame, bound, &m.item))
                    .flatten()
                    .map(|i| i.duration),
            ]
        }
        Op::ItemRestore(r) => vec![(r.mode == DeleteMode::Lift).then_some(r.item.duration)],
        Op::TrackCloseRange(c) => vec![c.to.checked_sub(c.from).ok(), None],
        Op::ClipInsert { .. } | Op::TrackOpenRange(_) => vec![None],
        _ => Vec::new(),
    }
}

fn moved<'a>(frame: &'a Project, bound: &BTreeMap<String, String>, id: &str) -> Option<&'a Item> {
    let id = bound.get(id).map_or(id, String::as_str);
    let (at, i) = find_item(frame, id)?;
    Some(&at.get(frame).items[i])
}

/// The legs of a move's other linked members in `frame`: each keeps its track and moves by
/// the named item's delta.
fn members(
    op: &Op,
    frame: &Project,
    bound: &BTreeMap<String, String>,
) -> Vec<(String, Rational, Option<Rational>)> {
    let Op::ItemMove(m) = op else {
        return Vec::new();
    };
    let Some(item) = moved(frame, bound, &m.item) else {
        return Vec::new();
    };
    let (Some(group), Ok(delta)) = (&item.common.link, m.at.checked_sub(item.start)) else {
        return Vec::new();
    };
    let overwrite = m.mode == InsertMode::Overwrite;
    frame
        .timelines
        .iter()
        .flat_map(|tl| &tl.tracks)
        .flat_map(|t| t.items.iter().map(move |i| (t, i)))
        .filter(|(_, i)| i.id != item.id && i.common.link.as_ref() == Some(group))
        .filter_map(|(t, i)| {
            let at = i.start.checked_add(delta).ok()?;
            Some((t.id.clone(), at, overwrite.then_some(i.duration)))
        })
        .collect()
}

/// Per op of `tx`, its [`Leg`], read in its own frame: `base` with our earlier ops applied in
/// `mode` (replayed only when a move needs it).
pub(super) fn legs(base: &Project, tx: &Tx, mode: ApplyMode) -> Result<Vec<Leg>, CoreError> {
    let none = BTreeMap::new();
    if !tx.ops.iter().any(|o| matches!(o, Op::ItemMove(_))) {
        let leg = |o: &Op| Leg {
            spans: spans(o, base, &none),
            members: Vec::new(),
        };
        return Ok(tx.ops.iter().map(leg).collect());
    }
    let mut run = Applier::new(base, tx.schema_version, mode, ApplyEnv::default())?;
    run.reserve(&tx.ops);
    let ids = &mut MemIds::after(base);
    let mut out = Vec::with_capacity(tx.ops.len());
    for (k, op) in tx.ops.iter().enumerate() {
        out.push(Leg {
            spans: spans(op, run.project(), run.bound()),
            members: members(op, run.project(), run.bound()),
        });
        run.op(k, op, ids)?;
    }
    Ok(out)
}

/// The link groups a put-back brings its items back into (an `item.restore` of one member, a
/// track or timeline put back with linked items): the group is read as written.
pub(super) fn groups(op: &Op) -> Vec<String> {
    let of = |items: &mut dyn Iterator<Item = &Item>| -> Vec<String> {
        let mut v: Vec<String> = items.filter_map(|i| i.common.link.clone()).collect();
        v.sort_unstable();
        v.dedup();
        v
    };
    match op {
        Op::ItemRestore(r) => of(&mut std::iter::once(&r.item)),
        Op::TrackRestore(r) => of(&mut r.track.items.iter()),
        Op::TimelineRestore(r) => of(&mut r.timeline.tracks.iter().flat_map(|t| &t.items)),
        _ => Vec::new(),
    }
}

/// Position `p` on `track`, recorded after `earlier` (an op's own earlier shifts), read back
/// before them.
pub(super) fn unshift(earlier: &[Shift], track: &str, p: &mut Rational) -> Result<(), CoreError> {
    for s in earlier.iter().rev().filter(|s| s.track == track) {
        let inverse = Shift {
            track: s.track.clone(),
            from: s.from.checked_add(s.by)?,
            by: s.by.checked_neg()?,
            op: s.op,
        };
        *p = StepMap::from_shifts(vec![inverse])
            .map(track, *p, Assoc::After)?
            .pos;
    }
    Ok(())
}

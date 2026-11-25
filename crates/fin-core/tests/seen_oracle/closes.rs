//! The exact check of a write that closes a range (`track.closeRange`, #724; lane C's decision
//! on #726): no `Case::Rippled` excuse. Its one shift per close is the only ripple ours makes,
//! so the window's records of the other author, replayed after ours, have their positions
//! mapped through it, as it lies in each record's own frame, and the two sides must be equal.

use fin_core::rebase::{Assoc, StepMap};
use fin_core::{CommittedTx, Op, Project, Rational, Shift, TrackCloseRange};

/// Whether `ops` close a range and every shift `own` records is a close's: the write the exact
/// check is for (another ripple of ours keeps the `Rippled` excuse).
pub fn exact(ops: &[Op], own: &[Shift]) -> bool {
    let close = |i: u32| matches!(ops.get(i as usize), Some(Op::TrackCloseRange(_)));
    ops.iter().any(|op| matches!(op, Op::TrackCloseRange(_))) && own.iter().all(|s| close(s.op))
}

/// Every timeline position `op` names, with its track, mutably.
pub fn positions(op: &mut Op) -> Vec<(String, &mut Rational)> {
    match op {
        Op::ItemInsert(i) => vec![(i.track.clone(), &mut i.at)],
        Op::ItemMove(m) => vec![(m.track.clone(), &mut m.at)],
        Op::ItemRestore(r) => {
            let fin_core::ItemRestore { item, track, .. } = &mut **r;
            vec![(track.clone(), &mut item.start)]
        }
        Op::ClipInsert { track, at, .. } => vec![(track.clone(), at)],
        Op::TrackCloseRange(c) => {
            let TrackCloseRange { track, from, to } = c;
            vec![(track.clone(), from), (track.clone(), to)]
        }
        Op::TrackOpenRange(o) => vec![(o.track.clone(), &mut o.at)],
        _ => Vec::new(),
    }
}

/// Record `c` with its positions mapped through `ours` (our closes' shifts, in `c`'s frame),
/// replayed on `p`; and the other members of each linked item it moves to a place the mapping
/// changed. Those move by the named item's delta, so one op cannot carry them as they were (the
/// limit `shifted_linked` names for ours): the sides may differ on those members alone.
pub fn mapped(p: &Project, c: &CommittedTx, ours: &[Shift]) -> (CommittedTx, Vec<String>) {
    let map = StepMap::from_shifts(ours.to_vec());
    let mut c = c.clone();
    let mut members = Vec::new();
    for op in &mut c.tx.ops {
        let moved = match op {
            Op::ItemMove(m) => Some(m.item.clone()),
            _ => None,
        };
        for (track, at) in positions(op) {
            let Ok(m) = map.map(&track, *at, Assoc::After) else {
                continue;
            };
            if m.pos != *at
                && let Some(id) = &moved
            {
                members.extend(group_of(p, id));
            }
            *at = m.pos;
        }
    }
    (c, members)
}

/// The other members of item `id`'s link group in `p`.
fn group_of(p: &Project, id: &str) -> Vec<String> {
    let items: Vec<&fin_core::Item> = p
        .timelines
        .iter()
        .flat_map(|tl| &tl.tracks)
        .flat_map(|t| &t.items)
        .collect();
    let Some(group) = items
        .iter()
        .find(|i| i.id == id)
        .and_then(|i| i.common.link.clone())
    else {
        return Vec::new();
    };
    items
        .iter()
        .filter(|i| i.id != id && i.common.link.as_ref() == Some(&group))
        .map(|i| i.id.clone())
        .collect()
}

/// `ours` (closes: each a removal of `[from + by, from)`) carried over record `c`, which ran in
/// the frame without them: each range's ends through `c`'s shifts, its start after and its end
/// before what `c` inserted there (an item put at a range's edge stays outside it).
pub fn carried(ours: &[Shift], c: &CommittedTx) -> Vec<Shift> {
    let map = StepMap::from_shifts(c.diff.shifts.clone());
    ours.iter()
        .map(|s| {
            let start = s.from.checked_add(s.by).unwrap();
            let at = |p, assoc| map.map(&s.track, p, assoc).map_or(p, |m| m.pos);
            let (start, end) = (at(start, Assoc::After), at(s.from, Assoc::Before));
            Shift {
                track: s.track.clone(),
                from: end,
                by: start.checked_sub(end).unwrap(),
                op: s.op,
            }
        })
        .collect()
}

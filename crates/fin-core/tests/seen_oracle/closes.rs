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

/// `p` with the `start` of items `ids` set to zero, each track's items in id order: the sides
/// compared on everything of those items but where they start.
pub fn unstarted(p: &Project, ids: &[String]) -> Project {
    let mut p = p.clone();
    for t in p.timelines.iter_mut().flat_map(|tl| &mut tl.tracks) {
        for i in t.items.iter_mut().filter(|i| ids.contains(&i.id)) {
            i.start = Rational::zero();
        }
        t.items.sort_by(|a, b| a.id.cmp(&b.id));
    }
    p
}

/// A linked ripple move of bob's onto the track ours closes, after the range: mapped through
/// our shift, the moved item lands where it is at the base, but its member on another track
/// moves by the mapped delta, a second earlier (`Case::LinkedMapped`).
#[test]
fn a_linked_move_onto_the_closed_track_is_linked_mapped() {
    use crate::common::moves::{link, move_to};
    use crate::common::{apply, audio_asset, insert, secs, with_clips};
    let t4: Op = fin_core::TrackAdd {
        id: "$t".into(),
        timeline: "tl1".into(),
        kind: fin_core::TrackKind::Video,
        index: None,
        name: None,
    }
    .into();
    let p = apply(
        &with_clips(&[4]),
        vec![
            t4,
            audio_asset("$b", secs(20)),
            insert("$s", "t2", secs(0), "$b", secs(0), secs(4)),
            insert("$x", "$t", secs(0), "a1", secs(10), secs(6)),
            link(&["c1", "$s"], "$l"),
        ],
    )
    .project;
    let mut log = super::Log::new(p);
    log.commit(
        "bob",
        "b1",
        vec![move_to("c1", "t3", secs(6), fin_core::InsertMode::Ripple)],
    );
    let close: Op = TrackCloseRange {
        track: "t3".into(),
        from: Rational::zero(),
        to: secs(1),
    }
    .into();
    let got = super::commutes_ops(&log, (0, 1), vec![close]).unwrap();
    assert!(matches!(got, super::Case::LinkedMapped), "{got:?}");
}

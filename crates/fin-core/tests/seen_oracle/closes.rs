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
/// replayed on `p`; and the other members of each linked item it moves that ours' shifts meet:
/// its place on the target track changed under the mapping, its source track is one ours
/// shifted (the item itself moved there, so the move's delta differs), or a member crosses a
/// shift of ours: in `before` (the state `c` ran on, without ours) the close moves the member's
/// start and where the named item's delta takes it by different amounts, so the close below
/// the move does not shift it as it does at the head (lane C on #724). Those move by the named
/// item's delta, so one op cannot carry them as they were (the limit `shifted_linked` names for
/// ours): the sides may differ on the tracks those members are on, and on nothing else.
pub fn mapped(
    p: &Project,
    before: &Project,
    c: &CommittedTx,
    ours: &[Shift],
) -> (CommittedTx, Vec<String>) {
    let map = StepMap::from_shifts(ours.to_vec());
    let shifted = |t: &str| ours.iter().any(|s| s.track == t);
    // How far the close moves `x` on `track`; `None` inside a range it removes.
    let by = |track: &str, x: Rational| {
        let q = map.map(track, x, Assoc::After).ok()?;
        q.pos.checked_sub(x).ok()
    };
    let crosses = |id: &str, at: Rational| {
        let Some((_, item)) = super::item_on(before, id) else {
            return false;
        };
        let delta = at.checked_sub(item.start).unwrap();
        group_of(before, id).iter().any(|m| {
            let Some((t, member)) = super::item_on(before, m) else {
                return false;
            };
            let end = member.start.checked_add(delta).unwrap();
            shifted(&t) && by(&t, member.start) != by(&t, end)
        })
    };
    let mut c = c.clone();
    let mut members = Vec::new();
    for op in &mut c.tx.ops {
        let moved = match op {
            Op::ItemMove(m) => Some((m.item.clone(), m.at)),
            _ => None,
        };
        let mut met = moved
            .as_ref()
            .and_then(|(id, _)| track_of(p, id))
            .is_some_and(|t| shifted(&t));
        met |= moved.as_ref().is_some_and(|(id, at)| crosses(id, *at));
        for (track, at) in positions(op) {
            let Ok(m) = map.map(&track, *at, Assoc::After) else {
                continue;
            };
            met |= moved.is_some() && m.pos != *at;
            *at = m.pos;
        }
        if met && let Some((id, _)) = &moved {
            members.extend(group_of(p, id));
        }
    }
    (c, members)
}

/// The items record `c` moves, each with its target track.
pub fn moves(c: &CommittedTx) -> Vec<(String, String)> {
    c.tx.ops
        .iter()
        .filter_map(|op| match op {
            Op::ItemMove(m) => Some((m.item.clone(), m.track.clone())),
            _ => None,
        })
        .collect()
}

/// The track item `id` is on in `p`.
pub fn track_of(p: &Project, id: &str) -> Option<String> {
    p.timelines
        .iter()
        .flat_map(|tl| &tl.tracks)
        .find(|t| t.items.iter().any(|i| i.id == id))
        .map(|t| t.id.clone())
}

/// The other members of item `id`'s link group in `p`.
pub fn group_of(p: &Project, id: &str) -> Vec<String> {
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

/// `ours` (closes: each a removal of `[from + by, from)`) carried over a record whose shifts
/// are `theirs`, made in the frame without them: each range's ends through those shifts, its
/// start after and its end before what the record inserted there (an item put at a range's
/// edge stays outside it).
pub fn carried(ours: &[Shift], theirs: &[Shift]) -> Vec<Shift> {
    let map = StepMap::from_shifts(theirs.to_vec());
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

/// Lane C's case (a): bob's linked move *off* the closed track. Alice saw c1 on `t3` after his
/// first move; his second moves it to `t1`. Below his record ours shifted c1 on `t3`, so the
/// move's delta, and its member c2 on `t2`, differ by the close's length.
#[test]
fn a_linked_move_off_the_closed_track_is_linked_mapped() {
    use crate::common::moves::{link, move_to};
    use crate::common::{apply, audio_asset, insert, secs, with_clips};
    let t3: Op = fin_core::TrackAdd {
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
            t3,
            audio_asset("$b", secs(20)),
            insert("$s", "t2", secs(0), "$b", secs(0), secs(4)),
            insert("$x", "$t", secs(0), "a1", secs(10), secs(6)),
            link(&["c1", "$s"], "$l"),
        ],
    )
    .project;
    let mut log = super::Log::new(p);
    let ripple = fin_core::InsertMode::Ripple;
    log.commit("bob", "b1", vec![move_to("c1", "t3", secs(6), ripple)]);
    log.commit("bob", "b2", vec![move_to("c1", "t1", secs(5), ripple)]);
    let close: Op = TrackCloseRange {
        track: "t3".into(),
        from: Rational::zero(),
        to: secs(1),
    }
    .into();
    let got = super::commutes_ops(&log, (1, 2), vec![close]).unwrap();
    assert!(matches!(got, super::Case::LinkedMapped), "{got:?}");
}

/// Lane C's case (b): the member's move overwrites. Bob overwrite-moves linked audio c4 from
/// `t3` into a gap on `t2`; its member c1 on `t1` lands 1 s later than below ours (the close
/// on `t2` moved the target back) and overwrites other items there: the sides differ on c1's
/// start and on what each placement carved (c3 on one side, c4's head on the other).
#[test]
fn a_linked_overwrite_move_onto_the_closed_track_is_linked_mapped() {
    use crate::common::moves::{link, move_to};
    use crate::common::{apply, audio_asset, insert, secs, with_clips};
    let t3: Op = fin_core::TrackAdd {
        id: "$t".into(),
        timeline: "tl1".into(),
        kind: fin_core::TrackKind::Audio,
        index: None,
        name: None,
    }
    .into();
    let p = apply(
        &with_clips(&[1, 1, 1, 2]),
        vec![
            t3,
            audio_asset("$b", secs(20)),
            insert("$bed", "t2", secs(0), "$b", secs(0), secs(2)),
            insert("$m", "$t", secs(0), "$b", secs(5), secs(1)),
            link(&["c1", "$m"], "$l"),
        ],
    )
    .project;
    let mut log = super::Log::new(p);
    let overwrite = fin_core::InsertMode::Overwrite;
    log.commit("bob", "b1", vec![move_to("c6", "t2", secs(3), overwrite)]);
    let close: Op = TrackCloseRange {
        track: "t2".into(),
        from: Rational::zero(),
        to: secs(1),
    }
    .into();
    let got = super::commutes_ops(&log, (0, 1), vec![close]).unwrap();
    assert!(matches!(got, super::Case::LinkedMapped), "{got:?}");
}

/// Close seed 10's minimal form: `t2`: `c1` (12 frames); `t4`: `c2|c3` (27, 17). Bob
/// overwrite-moves c3 to `t2` (r0, when `move_c3`), alice lifts c2 (r1), bob ripple-moves c1
/// to `t4` at `c1_at` (r2). Ours closes `t4` [13/30, 4/3) at base 3 (2 without r0), seen 0.
fn seed_10(move_c3: bool, c1_at: &str) -> (super::Log, usize) {
    seed_10_with(move_c3, &["c2"], c1_at, fin_core::InsertMode::Ripple)
}

/// [`seed_10`] with alice lifting `lifts` in r1 and bob's r2 moving c1 in `mode`.
fn seed_10_with(
    move_c3: bool,
    lifts: &[&str],
    c1_at: &str,
    mode: fin_core::InsertMode,
) -> (super::Log, usize) {
    use crate::common::gen4c::{Shape, base4c};
    use crate::common::moves::move_to;
    let s = Shape {
        lens: vec![vec![], vec![12], vec![27, 17]],
        linked: false,
        transitions: false,
        captions: 0,
        effects: false,
        pinned: false,
    };
    let p = base4c(&s);
    let on = |i: &str| super::item_on(&p, i).map(|(t, _)| t);
    assert_eq!((on("c2"), on("c3")), (Some("t4".into()), Some("t4".into())));
    let mut log = super::Log::new(p);
    if move_c3 {
        let overwrite = fin_core::InsertMode::Overwrite;
        log.commit("bob", "r0", vec![move_to("c3", "t2", r("1"), overwrite)]);
    }
    log.commit("alice", "r1", lifts.iter().map(|i| lift(i)).collect());
    log.commit("bob", "r2", vec![move_to("c1", "t4", r(c1_at), mode)]);
    let base = log.records.len();
    (log, base)
}

fn r(s: &str) -> Rational {
    s.parse().unwrap()
}

fn lift(id: &str) -> Op {
    fin_core::ItemDelete {
        item: id.into(),
        mode: fin_core::DeleteMode::Lift,
    }
    .into()
}

fn close_t4() -> Vec<Op> {
    vec![
        TrackCloseRange {
            track: "t4".into(),
            from: r("13/30"),
            to: r("4/3"),
        }
        .into(),
    ]
}

/// The judged conflicts of [`close_t4`] over `log`'s window from 0: (reason, against).
fn refusal(log: &super::Log, base: usize) -> Vec<(String, Option<String>)> {
    let got = log.judge(0, base as u64, close_t4()).unwrap_or_default();
    got.iter()
        .map(|c| (c.reason.clone(), c.against_tx.clone()))
        .collect()
}

/// Close seed 10: r2 only appended to the emptied `t4`, yet the close's range is not followed
/// to the old end there; read back through r2's shift it is [1/30, 14/15) at the seen frame,
/// which trims c3's head, and r0 moved c3 away since: refused, naming r0. Passed before: the
/// range followed to 0, so its span at the seen frame ended where c3 starts.
#[test]
fn a_close_reads_every_item_of_its_range_at_the_seen_frame() {
    let (log, base) = seed_10(true, "0");
    let got = super::commutes_ops(&log, (0, base), close_t4()).unwrap();
    assert!(matches!(got, super::Case::Refused), "{got:?}");
    let moved = "MOVED_SINCE_SEEN".to_string();
    assert_eq!(refusal(&log, base), vec![(moved, Some("r0".into()))]);
}

/// The counter-case: c3 untouched, and bob appends c1 after it on `t4`. What the range reads
/// at the seen frame (c2, which alice lifted herself, and c3's head) is where it was: passes.
#[test]
fn a_close_over_items_unmoved_since_seen_passes() {
    let (log, base) = seed_10(false, "2");
    assert_eq!(refusal(&log, base), vec![]);
    let got = super::commutes_ops(&log, (0, base), close_t4()).unwrap();
    assert!(!matches!(got, super::Case::Refused), "{got:?}");
}

/// c3 untouched, but bob's c1 lands at 0 on `t4`: his ripple moves c3, which the range trims,
/// under it since seen (D41): refused, naming r2, as before the fix.
#[test]
fn a_close_over_items_a_ripple_moved_since_seen_is_refused() {
    let (log, base) = seed_10(false, "0");
    let got = super::commutes_ops(&log, (0, base), close_t4()).unwrap();
    assert!(matches!(got, super::Case::Refused), "{got:?}");
    let moved = "MOVED_SINCE_SEEN".to_string();
    assert_eq!(refusal(&log, base), vec![(moved, Some("r2".into()))]);
}

/// Lane C's minimal case of close seeds 213, 421, 457, 517, 526, 533 and 559: `t1`: c1|c2|c3
/// (12 frames each), `t2`: c4, linked with c1. Bob overwrite-moves c4 within `t2` to 2 s, which
/// carries c1 on `t1` from 0 to 2 s, past the range ours closes there, [4/5, 9/10). Below ours
/// c1 lands at bob's delta; at the head the close shifts it back by 1/10: the named item's
/// track is not one ours shifts, but its member's is (`Case::LinkedMapped`).
#[test]
fn a_linked_member_carried_over_the_closed_track_is_linked_mapped() {
    use crate::common::gen4c::{Shape, base4c};
    use crate::common::moves::move_to;
    let s = Shape {
        lens: vec![vec![12, 12, 12], vec![12], vec![]],
        linked: true,
        transitions: false,
        captions: 0,
        effects: false,
        pinned: false,
    };
    let p = base4c(&s);
    let on = |i: &str| super::item_on(&p, i).map(|(t, _)| t);
    assert_eq!((on("c1"), on("c4")), (Some("t1".into()), Some("t2".into())));
    let mut log = super::Log::new(p);
    let overwrite = fin_core::InsertMode::Overwrite;
    log.commit("bob", "b1", vec![move_to("c4", "t2", r("2"), overwrite)]);
    let close: Op = TrackCloseRange {
        track: "t1".into(),
        from: r("4/5"),
        to: r("9/10"),
    }
    .into();
    let got = super::commutes_ops(&log, (0, 1), vec![close]).unwrap();
    assert!(matches!(got, super::Case::LinkedMapped), "{got:?}");
}

/// Both of alice's items on `t4` lifted by herself, then bob ripple-appends c1 to the emptied
/// track: the range lies past his append's end there, so it is read back through his shift
/// (`Plan::range`) to where it was at the seen frame, over what she lifted: passes, checked.
#[test]
fn a_close_past_an_append_over_own_lifts_passes() {
    let (log, base) = seed_10_with(false, &["c2", "c3"], "0", fin_core::InsertMode::Ripple);
    assert_eq!(refusal(&log, base), vec![]);
    let got = super::commutes_ops(&log, (0, base), close_t4()).unwrap();
    assert!(matches!(got, super::Case::Checked), "{got:?}");
}

/// Seed 10 with bob's c1 overwrite-moved to `t4` at 0: no shift, so the range is not followed
/// anywhere and reads c3's head at the seen frame, which r0 moved away since: refused, naming
/// r0.
#[test]
fn a_close_past_an_overwrite_append_is_refused() {
    let (log, base) = seed_10_with(true, &["c2"], "0", fin_core::InsertMode::Overwrite);
    let got = super::commutes_ops(&log, (0, base), close_t4()).unwrap();
    assert!(matches!(got, super::Case::Refused), "{got:?}");
    let moved = "MOVED_SINCE_SEEN".to_string();
    assert_eq!(refusal(&log, base), vec![(moved, Some("r0".into()))]);
}

/// A later record moves an item the linked member carved: `t1`: c1|c2|c3 (48, 12, 16 frames),
/// `t2`: c4|c5, `t4`: c6|c7|c8; c1 linked with c4. Bob ripple-deletes c5, overwrite-moves c4 to
/// `t4` at 17/6 (c1 on `t1` follows, past the range ours closes on `t4`, [0, 1/3)), ripple-moves
/// c3 to `t2` and ripple-deletes c2. c1 lands 1/3 apart on the two sides, so its overwrite cuts
/// c3 differently, and c3 carries that cut to `t2` (`Case::LinkedMapped`; seed 219 of
/// `measure_closes`).
#[test]
fn an_item_the_linked_member_carved_moved_on_is_linked_mapped() {
    use crate::common::gen4c::{Shape, base4c};
    use crate::common::moves::move_to;
    use fin_core::InsertMode::{Overwrite, Ripple};
    let s = Shape {
        lens: vec![vec![48, 12, 16], vec![12, 12], vec![12, 12, 39]],
        linked: true,
        transitions: false,
        captions: 0,
        effects: false,
        pinned: false,
    };
    let p = base4c(&s);
    let on = |i: &str| super::item_on(&p, i).map(|(t, _)| t);
    assert_eq!((on("c3"), on("c4")), (Some("t1".into()), Some("t2".into())));
    let mut log = super::Log::new(p);
    let delete = |id: &str| -> Op {
        fin_core::ItemDelete {
            item: id.into(),
            mode: fin_core::DeleteMode::Ripple,
        }
        .into()
    };
    log.commit("bob", "b1", vec![delete("c5")]);
    log.commit("bob", "b2", vec![move_to("c4", "t4", r("17/6"), Overwrite)]);
    log.commit("bob", "b3", vec![move_to("c3", "t2", r("0"), Ripple)]);
    log.commit("bob", "b4", vec![delete("c2")]);
    let close: Op = TrackCloseRange {
        track: "t4".into(),
        from: r("0"),
        to: r("1/3"),
    }
    .into();
    let got = super::commutes_ops(&log, (0, 4), vec![close]).unwrap();
    assert!(matches!(got, super::Case::LinkedMapped), "{got:?}");
}

/// Close seed 354 of `measure_closes`: c1 (`t1`) linked with c2 (`t2`). Bob ripple-moves c1 to
/// `t4` past the range ours closes there, [0, 1/30) (c2 follows by the mapped delta: mapped),
/// then moves c2 to an absolute place on `t2`: c2 starts apart on the two sides, so its delta,
/// and where c1 on `t4` lands, differ too (`Case::LinkedMapped`).
#[test]
fn a_later_move_of_a_mapped_member_is_linked_mapped() {
    use crate::common::gen4c::{Shape, base4c};
    use crate::common::moves::move_to;
    use fin_core::InsertMode::Ripple;
    let s = Shape {
        lens: vec![vec![12], vec![12], vec![12, 24, 18]],
        linked: true,
        transitions: false,
        captions: 0,
        effects: false,
        pinned: false,
    };
    let p = base4c(&s);
    let on = |i: &str| super::item_on(&p, i).map(|(t, _)| t);
    assert_eq!((on("c1"), on("c2")), (Some("t1".into()), Some("t2".into())));
    let mut log = super::Log::new(p);
    log.commit("bob", "b1", vec![move_to("c1", "t4", r("19/10"), Ripple)]);
    log.commit("bob", "b2", vec![move_to("c2", "t2", r("29/15"), Ripple)]);
    let close: Op = TrackCloseRange {
        track: "t4".into(),
        from: r("0"),
        to: r("1/30"),
    }
    .into();
    let got = super::commutes_ops(&log, (0, 2), vec![close]).unwrap();
    assert!(matches!(got, super::Case::LinkedMapped), "{got:?}");
}

/// Whether `left` and `right` differ only at or after the earliest place a `watched` item (a
/// mapped member, an item a member's overwrite cut) takes on each of `tracks`, on either side:
/// an item reaching past that place counts as after it, and so does a transition touching one.
/// A track none of them lies on, on either side, is not compared (as `super::only_on`).
pub fn only_after(
    left: Option<&Project>,
    right: Option<&Project>,
    tracks: &[String],
    watched: &[String],
) -> bool {
    let (Some(l), Some(r)) = (left, right) else {
        return false;
    };
    let on = |p: &Project, t: &str| {
        let tracks: Vec<&fin_core::Track> = p
            .timelines
            .iter()
            .flat_map(|tl| &tl.tracks)
            .filter(|x| x.id == t)
            .collect();
        tracks
            .into_iter()
            .flat_map(|x| &x.items)
            .filter(|i| watched.contains(&i.id))
            .map(|i| i.start)
            .min()
    };
    let earliest = |t: &str| on(l, t).into_iter().chain(on(r, t)).min();
    let froms: Vec<(&String, Option<Rational>)> = tracks.iter().map(|t| (t, earliest(t))).collect();
    let clear = |p: &Project| {
        let mut p = p.clone();
        for t in p.timelines.iter_mut().flat_map(|tl| &mut tl.tracks) {
            let Some((_, from)) = froms.iter().find(|(x, _)| **x == t.id) else {
                continue;
            };
            match from {
                Some(f) => t.items.retain(|i| !i.end().is_ok_and(|e| e > *f)),
                None => t.items.clear(),
            }
            let kept: Vec<String> = t.items.iter().map(|i| i.id.clone()).collect();
            t.transitions
                .retain(|x| x.between.iter().all(|i| kept.contains(i)));
        }
        p
    };
    clear(l) == clear(r)
}

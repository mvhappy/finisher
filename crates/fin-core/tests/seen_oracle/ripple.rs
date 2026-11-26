//! The oracle's exact check for a write of ours that ripples (#726). Below bob's records, ours
//! moves what lies after its ripples; his records, replayed after it as recorded, would then
//! name places in a frame without ours. Each place his record names is carried through ours'
//! ripples as they are in the state his record was made on ([`carried`]), and the sides must
//! then be equal: no excuse for any difference. Ours' places are read as the judge reads
//! them: an op's place back through ours' earlier ops' shifts to the base, back through bob's
//! records, then forward through ours' earlier ops as they apply below his records
//! ([`below`]).

use fin_core::rebase::{Assoc, Mapping, StepMap, split_diff};
use fin_core::{
    ApplyMode, CommittedTx, Diff, MemIds, Op, Project, Rational, Shift, Tx, apply_tx_mode,
};

use super::{item_on, placed, placements, read_back, shifted_linked};

/// Ours' shifts at the base (`own`, its diff there), per op.
pub fn steps(t: &Tx, own: &Diff) -> Vec<Vec<Shift>> {
    let diffs = split_diff(&t.ops, own).expect("ours' own diff splits");
    diffs.into_iter().map(|d| d.shifts).collect()
}

/// The places `op` names on a track that ours reads back, mutably: an insert's or move's `at`,
/// and a closed range's two ends or an opened one's `at` (#724).
fn ours_places(op: &mut Op) -> Vec<(String, &mut Rational)> {
    match op {
        Op::ItemInsert(_) | Op::ItemMove(_) | Op::TrackCloseRange(_) | Op::TrackOpenRange(_) => {
            super::closes::positions(op)
        }
        _ => Vec::new(),
    }
}

/// Ours' places in the base frame, per op of `sent` (planned on `frame`; `steps`: its shifts
/// there per op), as [`placements`] gives them (an insert's or move's own, and a linked move's
/// other members'): each where the op puts it after ours' earlier ops (`sent`'s prefix
/// applied on `frame`), read back on its own track through their shifts there, latest first,
/// as the judge reads it (`Assoc::After`). A member is read back on its track, not moved by the
/// named item's delta read back on the named item's: ours' earlier shifts on that track alone
/// move the delta, not where the member goes (placement seed 96).
pub fn based(
    frame: &Project,
    sent: &Tx,
    steps: &[Vec<Shift>],
    (mode, union): (ApplyMode, &Project),
) -> Vec<Vec<(String, Rational, bool)>> {
    (0..sent.ops.len())
        .map(|k| {
            let op = &sent.ops[k];
            let earlier: Vec<Shift> = steps[..k].iter().flatten().cloned().collect();
            if placed(op).is_none() || earlier.is_empty() {
                return placements(frame, op);
            }
            let prefix = Tx {
                ops: sent.ops[..k].to_vec(),
                ..sent.clone()
            };
            let after = apply_tx_mode(frame, &prefix, &mut MemIds::after(union), mode)
                .expect("ours' earlier ops apply where ours does");
            let back = StepMap::from_shifts(earlier).invert().unwrap();
            placements(&after.project, op)
                .into_iter()
                .map(|(track, p, linked)| {
                    let p = back.map(&track, p, Assoc::After).unwrap().pos;
                    (track, p, linked)
                })
                .collect()
        })
        .collect()
}

/// Ours (`sent`, planned on `frame`, the base; `steps`: its shifts there per op) placed on
/// `start`, below bob's records whose shifts are `shifts`, so that his ripples, replayed after
/// it, carry it where it is in the base (#635). Each op's place (an insert's or move's) is
/// mapped as a rebase maps ours (`Mapping`): back through ours' earlier ops' shifts at the
/// base; back through his shifts, the latest first, less a removal and put-back of one range
/// (`read_back`), as the judge reads ours' place; then forward through ours' earlier ops
/// re-run on `start`, each mirroring its inverse, so a place inside what an earlier op of ours
/// put there keeps its offset into it. A place no mirror recovers collapses to the start of
/// the range removed. Not a linked move's that a shift of his meets at its place in the base
/// frame (`shifted_linked`): its members move by the named item's delta, which a place read
/// back on one track would change on the others; it keeps its place as sent.
pub fn below(
    start: &Project,
    frame: &Project,
    (sent, steps): (&Tx, &[Vec<Shift>]),
    shifts: &[Vec<Shift>],
    (mode, union): (ApplyMode, &Project),
) -> Tx {
    let flat: Vec<Shift> = shifts.iter().flatten().cloned().collect();
    let base = based(frame, sent, steps, (mode, union));
    let mut out = sent.clone();
    for k in 0..out.ops.len() {
        if ours_places(&mut out.ops[k].clone()).is_empty() {
            continue;
        }
        if shifted_linked(&base[k], &flat) {
            continue;
        }
        // Ours' earlier ops as placed on `start`, re-run there.
        let rerun: Vec<Vec<Shift>> = if steps[..k].iter().any(|s| !s.is_empty()) {
            let prefix = Tx {
                ops: out.ops[..k].to_vec(),
                ..sent.clone()
            };
            apply_tx_mode(start, &prefix, &mut MemIds::after(union), mode)
                .ok()
                .and_then(|a| split_diff(&prefix.ops, &a.diff).ok())
                .map(|ds| ds.into_iter().map(|d| d.shifts).collect())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        for (track, at) in ours_places(&mut out.ops[k]) {
            let maps: Vec<StepMap> = (0..k)
                .rev()
                .map(|j| StepMap::from_shifts(steps[j].clone()).invert().unwrap())
                .chain([StepMap::from_shifts(read_back_all(shifts, &track))])
                .chain(
                    (0..k).map(|j| StepMap::from_shifts(rerun.get(j).cloned().unwrap_or_default())),
                )
                .collect();
            let mut m = Mapping::new();
            for x in &maps {
                m.push(x.clone());
            }
            for j in 0..k {
                m.set_own_mirror(k - 1 - j, k + 1 + j);
            }
            // A place no mirror recovers (inside what a record of bob's inserted) collapses.
            *at = m.map(&track, *at, Assoc::After).unwrap_or_else(|_| {
                maps.iter()
                    .fold(*at, |p, x| x.map(&track, p, Assoc::After).unwrap().pos)
            });
        }
    }
    out
}

/// The inverses of bob's records' `shifts` on `track`, latest first, less a removal and
/// put-back of one range (`read_back`).
fn read_back_all(shifts: &[Vec<Shift>], track: &str) -> Vec<Shift> {
    shifts
        .iter()
        .rev()
        .flat_map(|c| read_back(c, track))
        .map(|s| Shift {
            track: s.track.clone(),
            from: s.from.checked_add(s.by).unwrap(),
            by: s.by.checked_neg().unwrap(),
            op: s.op,
        })
        .collect()
}

/// The places record ops name on a track, mutably (`Op::positions_mut`, which is the crate's
/// own: an insert's or move's `at`, a put-back's start). The generator writes no alias op.
fn places_mut(op: &mut Op) -> Vec<(String, &mut Rational)> {
    match op {
        Op::ItemInsert(i) => vec![(i.track.clone(), &mut i.at)],
        Op::ItemMove(m) => vec![(m.track.clone(), &mut m.at)],
        Op::ItemRestore(r) => {
            let track = r.track.clone();
            vec![(track, &mut r.item.start)]
        }
        // A closed range's two ends, an opened one's place (#724).
        Op::TrackCloseRange(_) | Op::TrackOpenRange(_) => super::closes::positions(op),
        _ => Vec::new(),
    }
}

/// Bob's record `c`, made on `without` (the state before it, without ours), with each place
/// its ops name carried through ours' ripples there: ours (`sent`, planned on `frame`, the
/// base) placed on `without` as its author placed it (read back through `later`, the shifts of
/// bob's records from `c` on, as [`below`] reads them) and applied there, and each place of
/// his mapped through its shifts. A place at ours' insert goes after it (`Assoc::After`), as
/// ours, read back to a place his record inserts at, lands before what he inserts.
///
/// `None` when the carry is not defined: ours does not apply on `without`; a place of his
/// lies strictly inside a range ours removed (his record would need rebasing over ours, not
/// carrying); or a linked move of his whose members ours' ripples move unequally: they follow
/// the named item's delta, so carrying its place moves each by what ours' ripples did on the
/// named item's track, not on its own ([`members`]). Unequally at either end of the delta:
/// where the members land, or where they and the named item start, which ours' ripples on
/// the named item's track alone change the delta by (#767). Never asked for a linked move of
/// ours a shift of bob's meets: the caller keeps the excuse for it.
pub fn carried(
    without: &Project,
    frame: &Project,
    ours: (&Tx, &[Vec<Shift>]),
    later: &[Vec<Shift>],
    c: &CommittedTx,
    (mode, union): (ApplyMode, &Project),
) -> Option<CommittedTx> {
    let placed = below(without, frame, ours, later, (mode, union));
    let ours = apply_tx_mode(without, &placed, &mut MemIds::after(union), mode).ok()?;
    let map = StepMap::from_shifts(ours.diff.shifts);
    // How far ours' ripples move a place on a track; `None` for one inside a range removed.
    let by = |track: &str, p: Rational| {
        let q = map.map(track, p, Assoc::After).ok()?;
        (!q.across).then(|| q.pos.checked_sub(p).ok()).flatten()
    };
    let mut c = c.clone();
    for op in &mut c.tx.ops {
        let group = match op {
            Op::ItemMove(m) => members(without, &m.item, m.at),
            _ => None,
        };
        for (track, at) in places_mut(op) {
            let got = map.map(&track, *at, Assoc::After).ok()?;
            if got.across {
                return None;
            }
            let to = got.pos.checked_sub(*at).ok()?;
            if let Some(((t, start), members)) = &group {
                let from = by(t, *start)?;
                for m in members {
                    if by(&m.track, m.to)? != to || by(&m.track, m.start)? != from {
                        return None;
                    }
                }
            }
            *at = got.pos;
        }
    }
    Some(c)
}

/// A member of a link group a move of another member carries.
struct Member {
    track: String,
    /// Where it starts.
    start: Rational,
    /// Where the move puts it: moved by the named item's delta.
    to: Rational,
}

/// A move of `item` to `at` in `p`: the named item's track and start, and the other members
/// of its link group, each on its own track. `None` when it is linked to nothing.
fn members(p: &Project, item: &str, at: Rational) -> Option<((String, Rational), Vec<Member>)> {
    let (track, named) = item_on(p, item)?;
    let group = named.common.link.as_ref()?;
    let delta = at.checked_sub(named.start).ok()?;
    let members = p
        .timelines
        .iter()
        .flat_map(|tl| &tl.tracks)
        .flat_map(|t| t.items.iter().map(move |i| (t, i)))
        .filter(|(_, i)| i.id != named.id && i.common.link.as_ref() == Some(group))
        .filter_map(|(t, i)| {
            Some(Member {
                track: t.id.clone(),
                start: i.start,
                to: i.start.checked_add(delta).ok()?,
            })
        })
        .collect();
    Some(((track, named.start), members))
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use crate::common::gen4c::{Shape, base4c};
    use crate::common::{r, secs};
    use fin_core::{DeleteMode, InsertMode, ItemBody, ItemDelete, ItemInsert};

    /// `t2`: `c1|c2|c3` (`[0,2/5)`, `[2/5,4/5)`, `[4/5,6/5)`).
    fn three() -> Project {
        base4c(&Shape {
            lens: vec![vec![], vec![12, 12, 12], vec![]],
            linked: false,
            transitions: false,
            captions: 0,
            effects: false,
            pinned: false,
        })
    }

    fn put(at: &str, len: &str) -> Op {
        ItemInsert {
            id: "$i1".into(),
            track: "t2".into(),
            at: r(at),
            duration: r(len),
            mode: InsertMode::Ripple,
            body: ItemBody::Clip {
                asset: "a1".into(),
                source_in: secs(10),
                speed: secs(1),
            },
        }
        .into()
    }

    /// Bob appends `c4` at `6/5`; ours (seen 0, base 1) ripple-deletes `c1`. Below his record
    /// ours moves the track's end to `4/5`: his append, carried there, lands where the base
    /// has it. Checked, not excused, and counted.
    #[test]
    fn a_record_after_ours_ripple_is_carried_and_checked() {
        let mut log = Log::new(three());
        log.commit("bob", "r0", vec![put("6/5", "1/10")]);
        take_carried();
        let ours = vec![
            ItemDelete {
                item: "c1".into(),
                mode: DeleteMode::Ripple,
            }
            .into(),
        ];
        let got = commutes_ops(&log, (0, 1), ours);
        assert!(matches!(got, Ok(Case::Checked)), "{got:?}");
        assert_eq!(take_carried(), 1);
    }

    /// Bob ripple-inserts `c4` at `c1|c2`; ours, at the base, ripple-inserts at `c4`'s end.
    /// Read back below his record, ours is at the cut, before what he inserts: the sides
    /// differ, and the judge refuses it (`MOVED_SINCE_SEEN`). Were it passed, the oracle fails
    /// on it: no excuse for a ripple of ours any more.
    #[test]
    fn a_rippling_write_the_judge_refuses_would_fail_the_check() {
        let mut log = Log::new(three());
        log.commit("bob", "r0", vec![put("2/5", "1/10")]);
        let ours = vec![put("1/2", "1/10")];
        let got = commutes_ops(&log, (0, 1), ours.clone());
        assert!(matches!(got, Ok(Case::Refused)), "{got:?}");
        let got = passed_commutes(&log, (0, 1), ours).map_err(|e| e.to_string());
        assert!(got.as_ref().is_err_and(|e| e.contains(ORACLE)), "{got:?}");
    }
}

//! The seen-rev judgment's positions through the window (`seen_judge`, D41). A position an
//! op names is read in the frame of each state the judge compares: from the base down, it is
//! read back through each record's shifts ([`back_as`]), or, where a record of another author only
//! appended to its track and it is at or past the new end, it follows to the old end
//! ([`Appends::exempt`]): an append after an append passes. What of a record moved the
//! positions is [`geometry`].

use crate::error::CoreError;
use crate::model::Project;
use crate::time::Rational;
use crate::tx::{Change, CommittedTx, EntityKind, Shift};

use super::footprint::Footprint;
use super::map::{Assoc, StepMap};

/// Per track, whether a record (`before` → `after`) only appended to it, computed once per
/// track for all the positions of every op the record is compared for (#789: an op's swept
/// ranges add a position per item it trims or slides).
pub(super) struct Appends<'p> {
    before: &'p Project,
    after: &'p Project,
    /// Per track asked of: its end before the record and after it, when it only appended.
    ends: Vec<(String, Option<(Rational, Rational)>)>,
}

impl<'p> Appends<'p> {
    pub fn new(before: &'p Project, after: &'p Project) -> Appends<'p> {
        Appends {
            before,
            after,
            ends: Vec::new(),
        }
    }

    /// The end of `track` before the record when it only appended to the track and `p` is at
    /// or past the new end: the position is unhit and follows to that old end.
    pub fn exempt(&mut self, track: &str, p: Rational) -> Option<Rational> {
        let k = match self.ends.iter().position(|(t, _)| t == track) {
            Some(k) => k,
            None => {
                let (before, after) = (self.before, self.after);
                let ends = super::seen_reads::append(before, after, track).and_then(|old| {
                    let t = super::seen_reads::track(after, track)?;
                    Some((old, super::seen_reads::end_of(t)))
                });
                self.ends.push((track.to_string(), ends));
                self.ends.len() - 1
            }
        };
        let (old, new) = self.ends[k].1?;
        (p >= new).then_some(old)
    }
}

/// Position `p` on `track` read back through record `c`'s shifts there, latest first
/// ([`read_back`]), with `assoc`: `Assoc::After` for a position, `Assoc::Before` for the end
/// of a span, which stays before a range re-inserted at it (a swept range's are read
/// outwards, `seen_sweep`).
pub(super) fn back_as(
    c: &CommittedTx,
    track: &str,
    p: &mut Rational,
    assoc: Assoc,
) -> Result<(), CoreError> {
    for s in read_back(&c.diff.shifts, track) {
        let inverse = Shift {
            track: s.track.clone(),
            from: s.from.checked_add(s.by)?,
            by: s.by.checked_neg()?,
            op: s.op,
        };
        *p = StepMap::from_shifts(vec![inverse])
            .map(track, *p, assoc)?
            .pos;
    }
    Ok(())
}

/// One record's `shifts` on `track`, latest first, less each pair of consecutive ones there
/// whose second re-inserts exactly the range the first closed: a removal and put-back of the
/// same range, in one op or over two (an undo's `item.remove` and `item.restore`). Together
/// they move no position; read back one by one, they would carry a position at the range's
/// start or inside it to its end, another cut (#723).
pub(super) fn read_back<'s>(shifts: &'s [Shift], track: &str) -> Vec<&'s Shift> {
    let on: Vec<&Shift> = shifts.iter().filter(|s| s.track == track).collect();
    let mut out = Vec::with_capacity(on.len());
    let mut i = on.len();
    while i > 0 {
        if i > 1 && put_back(on[i - 2], on[i - 1]) {
            i -= 2;
            continue;
        }
        i -= 1;
        out.push(on[i]);
    }
    out
}

/// Whether shift `s` re-inserts exactly the range `q` closed.
fn put_back(q: &Shift, s: &Shift) -> bool {
    q.by.is_negative()
        && q.by.checked_neg().ok() == Some(s.by)
        && q.from.checked_add(q.by).ok() == Some(s.from)
}

/// What of record `c` moved the positions `at` (each a track, and whether the transition at
/// the position's cut changed): its item changes and its shifts on those tracks, and its
/// transition changes on a track where a cut's transition changed; in the record's order.
pub(super) fn geometry(c: &CommittedTx, at: &[(&str, bool)]) -> (Vec<Change>, Vec<Shift>) {
    let on = |t: &str, cut: bool| at.iter().any(|(x, c)| *x == t && (*c || !cut));
    let changes = c
        .diff
        .changes
        .iter()
        .filter(|ch| {
            let t = ch.track.as_deref().unwrap_or_default();
            match ch.kind {
                EntityKind::Item => on(t, false),
                EntityKind::Transition => on(t, true),
                _ => false,
            }
        })
        .cloned()
        .collect();
    let shifts = c
        .diff
        .shifts
        .iter()
        .filter(|s| on(&s.track, false))
        .cloned()
        .collect();
    (changes, shifts)
}

/// The changes of record `c` (`theirs`: its ops' footprints) made by the ops that used `list`.
pub(super) fn slot_changes(c: &CommittedTx, theirs: &[Footprint], list: &str) -> Vec<Change> {
    let ops: Vec<u32> = theirs
        .iter()
        .enumerate()
        .filter(|(_, f)| f.uses.iter().any(|u| u == list))
        .map(|(o, _)| u32::try_from(o).unwrap_or(u32::MAX))
        .collect();
    c.diff
        .changes
        .iter()
        .filter(|ch| ops.contains(&ch.op))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tx::{Diff, Tx};

    fn record(shifts: Vec<Shift>) -> CommittedTx {
        CommittedTx {
            rev: 1,
            tx: Tx {
                tx_id: "t".into(),
                author: "bob".into(),
                branch: "main".into(),
                base_rev: 0,
                schema_version: crate::model::SCHEMA_VERSION,
                args_hash: None,
                via: None,
                seen_rev: None,
                stack: None,
                subject: None,
                ops: Vec::new(),
            },
            diff: Diff {
                changes: Vec::new(),
                shifts,
            },
            bindings: Default::default(),
            link: None,
            min_schema_version: None,
        }
    }

    fn shift(track: &str, from: i64, by: i64, op: u32) -> Shift {
        Shift {
            track: track.into(),
            from: Rational::from_int(from),
            by: Rational::from_int(by),
            op,
        }
    }

    fn read(c: &CommittedTx, p: i64) -> Rational {
        let mut p = Rational::from_int(p);
        back_as(c, "t1", &mut p, Assoc::After).unwrap();
        p
    }

    /// `[2, 5)` on `t1` closed and re-inserted (over two ops, as an undo's `item.remove` and
    /// `item.restore`; a shift on another track between): a position at 2 or inside reads
    /// back where it is, not at 5.
    #[test]
    fn back_skips_a_removal_and_put_back_of_one_range() {
        let pair = record(vec![
            shift("t1", 5, -3, 0),
            shift("t2", 0, 4, 0),
            shift("t1", 2, 3, 1),
        ]);
        for p in [0, 2, 3, 4, 5, 7] {
            assert_eq!(read(&pair, p), Rational::from_int(p), "{p}");
        }
        // Read back one by one, the pair carries 2 and 3 to the range's end.
        let alone = |s: Shift| record(vec![s]);
        let mut p = Rational::from_int(3);
        back_as(&alone(shift("t1", 2, 3, 1)), "t1", &mut p, Assoc::After).unwrap();
        back_as(&alone(shift("t1", 5, -3, 0)), "t1", &mut p, Assoc::After).unwrap();
        assert_eq!(p, Rational::from_int(5));
        // Another range re-inserted is read back as before.
        let other = record(vec![shift("t1", 5, -3, 0), shift("t1", 2, 2, 1)]);
        assert_eq!(read(&other, 3), Rational::from_int(5));
    }
}

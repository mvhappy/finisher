//! The seen-rev judgment's positions through the window (`seen_judge`, D41). A position an
//! op names is read in the frame of each state the judge compares: from the base down, it is
//! read back through each record's shifts ([`back`]), or, where the record only appended to its
//! track and it is at or past the new end, it follows to the old end ([`exempt`]): an append
//! after an append passes. What of a record moved a position is [`geometry`].

use crate::error::CoreError;
use crate::model::Project;
use crate::time::Rational;
use crate::tx::{Change, CommittedTx, EntityKind, Shift};

use super::footprint::Footprint;
use super::map::{Assoc, StepMap};

/// The end of `track` before record (`before` → `after`) when it only appended to the track
/// and `p` is at or past the new end: the position is unhit and follows to that old end.
pub(super) fn exempt(
    before: &Project,
    after: &Project,
    track: &str,
    p: Rational,
) -> Option<Rational> {
    let old = super::seen_reads::append(before, after, track)?;
    let t = super::seen_reads::track(after, track)?;
    (p >= super::seen_reads::end_of(t)).then_some(old)
}

/// Position `p` on `track` read back through record `c`'s shifts there, latest first.
pub(super) fn back(c: &CommittedTx, track: &str, p: &mut Rational) -> Result<(), CoreError> {
    for s in c.diff.shifts.iter().rev().filter(|s| s.track == track) {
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

/// Position `p` read back through record `c` of our own author: to the old end when `c` only
/// appended there ([`exempt`]), else through its shifts.
pub(super) fn follow(
    c: &CommittedTx,
    track: &str,
    p: &mut Rational,
    before: &Project,
    after: &Project,
) -> Result<(), CoreError> {
    match exempt(before, after, track, *p) {
        Some(old) => {
            *p = old;
            Ok(())
        }
        None => back(c, track, p),
    }
}

/// What of record `c` moved a position on `track`: its item changes there and its shifts
/// there.
pub(super) fn geometry(c: &CommittedTx, track: &str) -> (Vec<Change>, Vec<Shift>) {
    let changes = c
        .diff
        .changes
        .iter()
        .filter(|ch| ch.kind == EntityKind::Item && ch.track.as_deref() == Some(track))
        .cloned()
        .collect();
    let shifts = c
        .diff
        .shifts
        .iter()
        .filter(|s| s.track == track)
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

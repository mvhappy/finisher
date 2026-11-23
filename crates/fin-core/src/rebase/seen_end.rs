//! The seen-rev judgment of a track-end position before the base (`rebase::seen_pos`, D41).
//!
//! An append is resolved at the head (the base): its position is the end of the track's last
//! item there, or a time on an empty track. The end its author saw at `seenRev` may have been
//! moved since with no shift: a lift of the last item, a strict or overwrite trim of its end, a
//! move or slide of it, a replacement. The records hold diffs, not extents, so that end cannot
//! be rebuilt from them; what is judged is whether another author's record could have moved
//! it. A record is then a conflict (`CHANGED_SINCE_SEEN`, `since.changes` the entries that
//! could) when it, on the position's track:
//! - removed an item or took it off the track;
//! - moved an item (`start`: a move or a slide) or changed it in more than one way;
//! - moved an item's end edge, unless an item that no record of the window changed since
//!   follows it at the base: an item untouched in between keeps its order, so the trimmed one
//!   was not the last.
//!
//! Additions alone are appends, which pass (decided, plan point 3); a shift is `walk`'s. A
//! removal or move of an item that was not the last refuses too: the window cannot tell it
//! from one that was (refuses more, never less).

use crate::model::{Project, Track};
use crate::ops::Edge;
use crate::ops::util::tracks;
use crate::tx::{Change, ChangeKind, CommittedTx, EntityKind};

use super::conflict::reasons;
use super::seen::{Hit, Theirs};

/// The parameter an item move or slide records (`item.move`, `item.slide`: its start).
const START: &str = "start";

/// The earliest record of another author in `before` that could have moved the end of
/// `track` (module docs), for op `k`'s track-end position; `base`: the project at the base.
pub(super) fn end_hit(
    k: usize,
    base: &Project,
    track: &str,
    before: &[CommittedTx],
    theirs: &Theirs,
) -> Option<Hit> {
    let at_base = tracks(base).find(|t| t.id == track);
    before.iter().enumerate().find_map(|(i, c)| {
        theirs[i].as_ref()?;
        let changes: Vec<Change> = c
            .diff
            .changes
            .iter()
            .filter(|ch| {
                ch.kind == EntityKind::Item
                    && ch.track.as_deref() == Some(track)
                    && moves_end(ch)
                    && !followed(ch, at_base, &before[i..])
            })
            .cloned()
            .collect();
        (!changes.is_empty()).then(|| Hit {
            op: k,
            reason: reasons::CHANGED_SINCE_SEEN,
            rec: i,
            changes,
            shifts: Vec::new(),
        })
    })
}

/// Whether item change `ch` can move the end of the track it is on.
fn moves_end(ch: &Change) -> bool {
    match ch.change {
        ChangeKind::Added => false,
        ChangeKind::Removed => true,
        ChangeKind::Updated => match (ch.edge, ch.path.as_deref()) {
            (Some(e), _) => e == Edge::End,
            (None, Some(p)) => p == START,
            (None, None) => true,
        },
    }
}

/// Whether `ch`, an end-edge move made by `from[0]`, is of an item an untouched one follows at
/// the base: the item and its follower are on `track` there, neither is changed by a later
/// record of `from` and the follower by none of them, so the order between them held all along.
fn followed(ch: &Change, track: Option<&Track>, from: &[CommittedTx]) -> bool {
    if ch.edge != Some(Edge::End) {
        return false;
    }
    let Some(t) = track else { return false };
    let named = |recs: &[CommittedTx], id: &str| {
        recs.iter()
            .any(|c| c.diff.changes.iter().any(|x| x.id == id))
    };
    let Some(x) = t.items.iter().find(|i| i.id == ch.id) else {
        return false;
    };
    let Ok(end) = x.end() else { return false };
    !named(&from[1..], &x.id)
        && t.items
            .iter()
            .any(|z| z.start >= end && z.id != x.id && !named(from, &z.id))
}

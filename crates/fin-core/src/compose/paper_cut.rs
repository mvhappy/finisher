//! The ops of a paper edit (plan 8C Task 19; review B1): the removed timeline intervals cut out
//! of a clip and of every member of its link group, in sync.
//!
//! - **Points.** Every removal bound strictly inside some member is a point, numbered
//!   `1..` from the left. Each member is split at the points strictly inside it, right to
//!   left, so each split cuts the member's left part (its id): the right part made at point
//!   `k` is `$cut<k>` for the clip and `$cut<k>_<j>` for member `j`. A point less than a frame
//!   from a member's edge cannot be split there: `INVALID_REQUEST {reason: linkedEdge}`.
//! - **Unlinked first.** A linked clip's group is dissolved (`item.unlink`) so that each
//!   member's removed pieces are deleted (`item.delete`, ripple, right to left) on their own,
//!   never through the group: a member only loses the removed time it spans.
//! - **Sync.** A member that starts after some removed time (a J/L cut, or a member starting
//!   inside a removed interval) loses less than the clip before its content, so its kept pieces
//!   then move left by the difference (`item.move`, overwrite, left to right). Nothing else of
//!   its track may lie in the room they move into: `INVALID_REQUEST {reason: linkedNoRoom}`.
//!   Members sharing a track are `INVALID_REQUEST {reason: linkedSameTrack}`.
//! - **Relinked.** The kept pieces between two removed intervals (one segment of the timeline)
//!   are linked again, one group per segment holding two or more (`$link<s>`, `s` the segment).

use std::collections::BTreeMap;

use serde_json::json;

use crate::error::CoreError;
use crate::model::{Item, Project};
use crate::ops::util::{item_index, members};
use crate::ops::{
    DeleteMode, InsertMode, ItemDelete, ItemLink, ItemMove, ItemSplit, ItemUnlink, Op,
};
use crate::time::{Rational, frame_duration};

fn refuse(reason: &str, message: String, member: &str) -> CoreError {
    CoreError::new("INVALID_REQUEST", message)
        .with_details(json!({ "reason": reason, "member": member }))
        .with_fix("unlink the clip's members (fin item unlink) or move them, then edit by the transcript again")
}

/// One member of the clip's group: its id, track and extent.
struct Member {
    id: String,
    track: String,
    start: Rational,
    end: Rational,
}

/// The splits, ripple deletes, sync moves and relinks removing `pieces` (timeline intervals,
/// in order, inside the clip) from `item` and its link group (module docs).
pub(crate) fn cut_ops(
    project: &Project,
    item: &Item,
    pieces: &[(Rational, Rational, [u32; 2])],
    rate: Rational,
) -> Result<Vec<Op>, CoreError> {
    let frame = frame_duration(rate)?;
    let mut list = Vec::new();
    for id in members(project, &item.id)? {
        let (ti, i) = item_index(project, &id)?;
        let m = &ti.get(project).items[i];
        list.push(Member {
            id,
            track: ti.get(project).id.clone(),
            start: m.start,
            end: m.start.checked_add(m.duration)?,
        });
    }
    for (j, m) in list.iter().enumerate() {
        if list[..j].iter().any(|o| o.track == m.track) {
            return Err(refuse(
                "linkedSameTrack",
                format!("linked items {} share track {}", m.id, m.track),
                &m.id,
            ));
        }
    }
    let inside = |p: &Rational| list.iter().any(|m| m.start < *p && *p < m.end);
    let mut points: Vec<Rational> = pieces
        .iter()
        .flat_map(|(l, r, _)| [*l, *r])
        .filter(inside)
        .collect();
    points.sort();
    points.dedup();
    let removed = |a: Rational, b: Rational| -> Result<bool, CoreError> {
        let mid = a.checked_add(b)?.checked_div(Rational::from_int(2))?;
        Ok(pieces.iter().any(|(l, r, _)| *l <= mid && mid <= *r))
    };
    let linked = list.len() > 1;
    let mut ops: Vec<Op> = Vec::new();
    if let Some(group) = item.common.link.clone().filter(|_| linked) {
        ops.push(ItemUnlink { group, items: None }.into());
    }
    let (mut deletes, mut moves) = (Vec::new(), Vec::new());
    // Segment index → the kept pieces in it.
    let mut segments: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for (j, m) in list.iter().enumerate() {
        let name = |k: usize| {
            if j == 0 {
                format!("$cut{}", k + 1)
            } else {
                format!("$cut{}_{j}", k + 1)
            }
        };
        let inner: Vec<(usize, Rational)> = points
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, p)| m.start < *p && *p < m.end)
            .collect();
        for (_, p) in &inner {
            if p.checked_sub(m.start)? < frame || m.end.checked_sub(*p)? < frame {
                return Err(refuse(
                    "linkedEdge",
                    format!(
                        "a cut at {p} lies within a frame of linked item {}'s edge",
                        m.id
                    ),
                    &m.id,
                ));
            }
        }
        for (k, p) in inner.iter().rev() {
            ops.push(
                ItemSplit {
                    item: m.id.clone(),
                    offset: p.checked_sub(m.start)?,
                    id: name(*k),
                }
                .into(),
            );
        }
        // The member's pieces: (id, from, to).
        let mut bounds = vec![(m.id.clone(), m.start)];
        bounds.extend(inner.iter().map(|(k, p)| (name(*k), *p)));
        let mut kept: Vec<(String, Rational, Rational)> = Vec::new();
        let mut gone: Vec<String> = Vec::new();
        for (n, (id, from)) in bounds.iter().enumerate() {
            let to = bounds.get(n + 1).map_or(m.end, |b| b.1);
            if removed(*from, to)? {
                gone.push(id.clone());
            } else {
                kept.push((id.clone(), *from, to));
            }
        }
        deletes.extend(gone.into_iter().rev().map(|id| {
            Op::from(ItemDelete {
                item: id,
                mode: DeleteMode::Ripple,
            })
        }));
        // The removed time before the member's start, which no delete of its own covers.
        let mut short = Rational::zero();
        for (l, r, _) in pieces {
            if *l < m.start {
                short = short.checked_add(m.start.min(*r).checked_sub(*l)?)?;
            }
        }
        if short.is_positive() && !kept.is_empty() {
            let room = m.start.checked_sub(short)?;
            let (ti, _) = item_index(project, &m.id)?;
            let blocked = ti.get(project).items.iter().any(|o| {
                o.id != m.id
                    && o.start < m.start
                    && o.start.checked_add(o.duration).is_ok_and(|e| e > room)
            });
            if blocked {
                return Err(refuse(
                    "linkedNoRoom",
                    format!(
                        "linked item {} would move back {short} s over another item of track {}",
                        m.id, m.track
                    ),
                    &m.id,
                ));
            }
            let mut at = m.start;
            for (id, from, to) in &kept {
                moves.push(Op::from(ItemMove {
                    item: id.clone(),
                    track: m.track.clone(),
                    at: at.checked_sub(short)?,
                    mode: InsertMode::Overwrite,
                }));
                at = at.checked_add(to.checked_sub(*from)?)?;
            }
        }
        for (id, from, _) in kept {
            let seg = pieces.iter().filter(|(_, r, _)| *r <= from).count();
            segments.entry(seg).or_default().push(id);
        }
    }
    ops.extend(deletes);
    ops.extend(moves);
    if linked {
        for (s, items) in segments {
            if items.len() > 1 {
                ops.push(
                    ItemLink {
                        items,
                        id: format!("$link{s}"),
                    }
                    .into(),
                );
            }
        }
    }
    Ok(ops)
}

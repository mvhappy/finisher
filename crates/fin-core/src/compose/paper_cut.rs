//! The ops of a paper edit (plan 8C Task 19; review B1): the removed timeline intervals cut out
//! of a clip and of every member of its link group, in sync.
//!
//! - **Points.** Every removal bound strictly inside some member is a point, numbered
//!   `1..` from the left. Each member is split at the points strictly inside it, right to
//!   left, so each split cuts the member's left part (its id): the right part made at point
//!   `k` is `$cut<k>` for the clip and `$cut<k>_<j>` for member `j`. A point less than a frame
//!   from a member's edge cannot be split there: `INVALID_REQUEST {reason: linkedEdge}`.
//! - **Unlinked first.** A linked clip's group is dissolved (`item.unlink`) so that each
//!   member's removed pieces are deleted (`item.delete`, ripple) on their own, never through
//!   the group: a member only loses the removed time it spans.
//! - **Every track shortens alike** (re-review 2). The removed time a member does not span
//!   (before its start, as in a J/L cut, or past its end) must be a free gap on its track, at
//!   least a frame long; it is closed by a stand-in clip inserted there and deleted with ripple
//!   in the same transaction. So each member track loses the clip track's total removed time
//!   at the same places, and the member and everything after it on its track stay aligned with
//!   the clip's track. Each track's deletes and closes run right to left. Refusals
//!   (`INVALID_REQUEST {reason}`): `linkedNoRoom` (another item lies in such a gap),
//!   `linkedEdge` (a cut, or such a gap, within a frame of a member's edge),
//!   `linkedSameTrack` (two members on one track), `linkedKind {kind}` (a member that is not a
//!   clip where a stand-in is needed), and `transitionAtCut` (a removed piece at an edge of the
//!   clip, linked or not, or of a member that a transition meets; shifts keep transitions,
//!   deletes would drop them). The stand-in is a clip of the member's asset from its start,
//!   slowed to `min(1, asset / gap)` so any gap fits it. It is a transient item: the
//!   transaction's diff and events show it inserted and deleted, and it takes (burns) an item
//!   id.
//! - **Relinked.** The kept pieces between two removed intervals (one segment of the timeline)
//!   are linked again, one group per segment holding two or more (`$link<s>`, `s` the segment).

use std::collections::BTreeMap;

use serde_json::json;

use crate::error::CoreError;
use crate::model::{Item, ItemBody, Project};
use crate::ops::util::{item_index, members};
use crate::ops::{
    DeleteMode, InsertMode, ItemDelete, ItemInsert, ItemLink, ItemSplit, ItemUnlink, Op,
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
    let mut closes: Vec<Op> = Vec::new();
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
        let mut kept: Vec<(String, Rational)> = Vec::new();
        let mut gone: Vec<String> = Vec::new();
        for (n, (id, from)) in bounds.iter().enumerate() {
            let to = bounds.get(n + 1).map_or(m.end, |b| b.1);
            if removed(*from, to)? {
                gone.push(id.clone());
            } else {
                kept.push((id.clone(), *from));
            }
        }
        let (ti, mi) = item_index(project, &m.id)?;
        let track = ti.get(project);
        // A deleted piece at the item's edge would drop a transition there (re-review 1).
        let first_gone = gone.first() == Some(&m.id);
        let last_gone = bounds.last().is_some_and(|(id, _)| gone.contains(id));
        let at_edge = track.transitions.iter().any(|tr| {
            (first_gone && tr.between[1] == m.id) || (last_gone && tr.between[0] == m.id)
        });
        if at_edge {
            return Err(CoreError::new(
                "INVALID_REQUEST",
                format!(
                    "the cut removes an edge of {} that a transition of track {} meets",
                    m.id, m.track
                ),
            )
            .with_details(json!({ "reason": "transitionAtCut", "item": m.id, "track": m.track }))
            .with_fix(
                "remove the transition (fin transition remove) or keep the words at that edge",
            ));
        }
        // The track's events, closed right to left: the member's removed pieces (deleted)
        // and the removed time it does not span (a free gap, closed by a stand-in deleted
        // at once), so the whole track after each removal shifts as the clip's does.
        let mut events: Vec<(Rational, Vec<Op>)> = Vec::new();
        for (id, from) in &bounds {
            if gone.contains(id) {
                events.push((
                    *from,
                    vec![Op::from(ItemDelete {
                        item: id.clone(),
                        mode: DeleteMode::Ripple,
                    })],
                ));
            }
        }
        // The stand-in: a clip of the member's asset from its start, slowed so that a gap
        // longer than the asset still fits it (speed `min(1, asset / gap)`). Another kind of
        // member has no stand-in that every gap fits: refused.
        let body = &track.items[mi].body;
        let stand_in = |len: Rational| -> Result<ItemBody, CoreError> {
            let ItemBody::Clip { asset, .. } = body else {
                return Err(CoreError::new(
                    "INVALID_REQUEST",
                    format!(
                        "linked item {} is a {}: its track cannot lose removed time it does not span",
                        m.id,
                        body.kind_name()
                    ),
                )
                .with_details(json!({ "reason": "linkedKind", "member": m.id,
                                      "kind": body.kind_name() }))
                .with_fix("unlink it (fin item unlink), then edit by the transcript again"));
            };
            let one = Rational::from_int(1);
            let speed = match project.assets.get(asset).and_then(|a| a.duration) {
                Some(d) if d < len => d.checked_div(len)?,
                _ => one,
            };
            Ok(ItemBody::Clip {
                asset: asset.clone(),
                source_in: Rational::zero(),
                speed,
            })
        };
        for (g, (l, r, _)) in pieces.iter().enumerate() {
            for (a, b) in [(*l, m.start.min(*r)), (m.end.max(*l), *r)] {
                if a >= b {
                    continue;
                }
                if b.checked_sub(a)? < frame {
                    return Err(refuse(
                        "linkedEdge",
                        format!(
                            "removed time {a} to {b} beside linked item {} is under a frame",
                            m.id
                        ),
                        &m.id,
                    ));
                }
                let taken = track.items.iter().any(|o| {
                    o.id != m.id
                        && o.start < b
                        && o.start.checked_add(o.duration).is_ok_and(|e| e > a)
                });
                if taken {
                    return Err(refuse(
                        "linkedNoRoom",
                        format!(
                            "track {} holds another item where {a} to {b} is removed beside linked item {}",
                            m.track, m.id
                        ),
                        &m.id,
                    ));
                }
                let id = format!("$gap{}_{j}_{}", g + 1, usize::from(a >= m.end));
                events.push((
                    a,
                    vec![
                        Op::from(ItemInsert {
                            id: id.clone(),
                            track: m.track.clone(),
                            at: a,
                            duration: b.checked_sub(a)?,
                            mode: InsertMode::Overwrite,
                            body: stand_in(b.checked_sub(a)?)?,
                        }),
                        Op::from(ItemDelete {
                            item: id,
                            mode: DeleteMode::Ripple,
                        }),
                    ],
                ));
            }
        }
        events.sort_by_key(|x| std::cmp::Reverse(x.0));
        closes.extend(events.into_iter().flat_map(|(_, o)| o));
        for (id, from) in kept {
            let seg = pieces.iter().filter(|(_, r, _)| *r <= from).count();
            segments.entry(seg).or_default().push(id);
        }
    }
    ops.extend(closes);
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

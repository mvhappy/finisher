//! The ops of a paper edit (plan 8C Task 19; review B1; #724): the removed timeline intervals
//! closed on the clip's track and on the track of every member of its link group, in sync.
//!
//! - **Closed per track.** Each removed piece `[l, r)` is taken out of every followed track by
//!   one `track.closeRange` (schema 11), right to left: whatever lies there goes (an item wholly
//!   inside it removed, one overlapping an edge trimmed), and everything after it on the track
//!   moves back by the piece's length. So each followed track loses the clip's removed time at
//!   the same places, and what follows stays aligned with the clip's track, whatever the member
//!   spans (a J/L cut's neighbour, a music bed on a member's track). The followed tracks are the
//!   clip's and its members' (each once); other tracks (captions from the same transcript, a
//!   bed on a track no member is on) do not follow (#728). A locked one refuses the edit
//!   (`TRACK_LOCKED`, the op's).
//! - **Split first.** An item strictly containing a piece (the clip around a removed word, a bed
//!   under it) is split at `l` (`item.split`) just before the piece is closed, as the close
//!   refuses to split (`OVERWRITE_SPLITS_ITEM`): the right part made for piece `g` (1-based, left
//!   to right) is `$cut<g>` on the clip's track and `$cut<g>_<j>` on member `j`'s. A split or a
//!   trimmed remainder under a frame is `INVALID_REQUEST {reason: linkedEdge}`; a caption, which
//!   `item.split` cannot cut, strictly containing a piece is `{reason: linkedKind, kind}`.
//! - **Transitions.** The close drops a transition whose items no longer touch: one with an item
//!   wholly inside a piece, or one leaving an item that is split (its left part no longer meets
//!   the next item). Either is refused, `{reason: transitionAtCut}`; any other transition on a
//!   followed track survives (its items touch again at `l`).
//! - **Unlinked, then relinked.** A linked clip's group is dissolved first (`item.unlink`), so
//!   no op reaches a member through the group. The kept pieces between two removed intervals
//!   (one segment of the timeline) are linked again, one group per segment holding two or more
//!   (`$link<s>`, `s` the segment).

use std::collections::BTreeMap;

use serde_json::json;

use crate::error::CoreError;
use crate::model::{Item, ItemBody, Project, Track};
use crate::ops::util::{item_index, members, track_index};
use crate::ops::{ItemLink, ItemSplit, ItemUnlink, Op, TrackCloseRange};
use crate::time::{Rational, frame_duration};

fn refuse(reason: &str, message: String, item: &str) -> CoreError {
    CoreError::new("INVALID_REQUEST", message)
        .with_details(json!({ "reason": reason, "member": item, "item": item }))
        .with_fix("unlink the clip's members (fin item unlink) or move them, then edit by the transcript again")
}

/// One member of the clip's group: its id, track and extent.
struct Member {
    id: String,
    track: String,
    start: Rational,
    end: Rational,
}

/// A removed piece: `[l, r)` on the timeline, with its removed words.
type Piece = (Rational, Rational, [u32; 2]);

/// The unlink, per followed track the splits and closes, and the relinks removing `pieces`
/// (timeline intervals, in order, inside the clip) from `item` and its link group (module docs).
/// Returns the ops and the followed tracks.
pub(crate) fn cut_ops(
    project: &Project,
    item: &Item,
    pieces: &[Piece],
    rate: Rational,
) -> Result<(Vec<Op>, Vec<String>), CoreError> {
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
    let linked = list.len() > 1;
    let mut ops: Vec<Op> = Vec::new();
    if let Some(group) = item.common.link.clone().filter(|_| linked) {
        ops.push(ItemUnlink { group, items: None }.into());
    }
    // Each followed track once, named after the first member on it.
    let mut tracks: Vec<(usize, String)> = Vec::new();
    for (j, m) in list.iter().enumerate() {
        if !tracks.iter().any(|(_, t)| *t == m.track) {
            tracks.push((j, m.track.clone()));
        }
    }
    // Per followed track, its splits (piece → the id of the right part) for the kept pieces.
    let mut splits: BTreeMap<String, Vec<(usize, String)>> = BTreeMap::new();
    for (j, id) in &tracks {
        let track = track_index(project, id)?.get(project);
        let name = |g: usize| {
            if *j == 0 {
                format!("$cut{}", g + 1)
            } else {
                format!("$cut{}_{j}", g + 1)
            }
        };
        let made = splits.entry(id.clone()).or_default();
        for (g, (l, r, _)) in pieces.iter().enumerate().rev() {
            if let Some(split) = check_piece(track, (*l, *r), frame)? {
                ops.push(
                    ItemSplit {
                        item: split.id.clone(),
                        offset: l.checked_sub(split.start)?,
                        id: name(g),
                    }
                    .into(),
                );
                made.push((g, name(g)));
            }
            ops.push(
                TrackCloseRange {
                    track: id.clone(),
                    from: *l,
                    to: *r,
                }
                .into(),
            );
        }
    }
    if linked {
        relink(&list, pieces, &splits, &mut ops)?;
    }
    Ok((ops, tracks.into_iter().map(|(_, t)| t).collect()))
}

/// The item on `track` a close of `[l, r)` splits (strictly containing it), after checking
/// what the close does there: a split or a trimmed remainder under a `frame` is `linkedEdge`, a
/// caption to split is `linkedKind`, a transition the close would drop is `transitionAtCut`
/// (module docs).
fn check_piece<'a>(
    track: &'a Track,
    (l, r): (Rational, Rational),
    frame: Rational,
) -> Result<Option<&'a Item>, CoreError> {
    let mut split = None;
    let mut gone: Vec<&str> = Vec::new();
    for it in &track.items {
        let (s, e) = (it.start, it.start.checked_add(it.duration)?);
        if e <= l || s >= r {
            continue;
        }
        if s >= l && e <= r {
            gone.push(&it.id);
            continue;
        }
        // What stays of it before `l` (a trimmed end, or a split's left part) and after `r`.
        let short = |a: Rational, b: Rational| b.checked_sub(a).map(|x| x < frame);
        if (s < l && short(s, l)?) || (e > r && short(r, e)?) {
            return Err(refuse(
                "linkedEdge",
                format!(
                    "the cut {l} to {r} on track {} leaves under a frame of item {}",
                    track.id, it.id
                ),
                &it.id,
            ));
        }
        if s < l && e > r {
            if let ItemBody::Caption { .. } = it.body {
                return Err(CoreError::new(
                    "INVALID_REQUEST",
                    format!(
                        "caption {} on track {} would have to be split at {l}",
                        it.id, track.id
                    ),
                )
                .with_details(json!({ "reason": "linkedKind", "member": it.id,
                                      "item": it.id, "kind": it.body.kind_name() }))
                .with_fix("unlink it (fin item unlink), then edit by the transcript again"));
            }
            split = Some(it);
        }
    }
    let dropped = track.transitions.iter().find(|tr| {
        tr.between.iter().any(|x| gone.contains(&x.as_str()))
            || split.is_some_and(|s| tr.between[0] == s.id)
    });
    if let Some(tr) = dropped {
        return Err(CoreError::new(
            "INVALID_REQUEST",
            format!(
                "the cut {l} to {r} drops transition {} of track {}",
                tr.id, track.id
            ),
        )
        .with_details(json!({ "reason": "transitionAtCut", "transition": tr.id,
                              "item": tr.between, "track": track.id }))
        .with_fix("remove the transition (fin transition remove) or keep the words at that edge"));
    }
    Ok(split)
}

/// One `item.link` per segment holding two or more kept pieces of the members (`$link<s>`).
fn relink(
    list: &[Member],
    pieces: &[Piece],
    splits: &BTreeMap<String, Vec<(usize, String)>>,
    ops: &mut Vec<Op>,
) -> Result<(), CoreError> {
    let mut segments: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for m in list {
        // The member's parts: its own id from its start, then each right part it was split
        // into (at a piece's `l`), in order.
        let mut parts = vec![(m.start, m.id.clone())];
        for (g, id) in splits.get(&m.track).into_iter().flatten().rev() {
            let l = pieces[*g].0;
            if m.start < l && l < m.end {
                parts.push((l, id.clone()));
            }
        }
        // The member's kept intervals' starts: its extent less the pieces.
        let mut at = m.start;
        let mut kept = Vec::new();
        for (l, r, _) in pieces {
            if *l > at && at < m.end {
                kept.push(at);
            }
            if *r > at {
                at = *r;
            }
        }
        if at < m.end {
            kept.push(at);
        }
        for from in kept {
            let Some((_, id)) = parts.iter().rev().find(|(s, _)| *s <= from) else {
                continue;
            };
            let seg = pieces.iter().filter(|(_, r, _)| *r <= from).count();
            segments.entry(seg).or_default().push(id.clone());
        }
    }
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
    Ok(())
}

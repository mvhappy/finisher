//! `compose::paper_edit` (plan 8C Decision 22, review focus 6): a clip edited by its transcript.
//! Words are cut (or kept) by range; the clip is split where people expect a cut, inside the
//! silence between words, on a frame boundary, and the removed pieces are deleted with ripple,
//! all in one transaction.
//!
//! **Cut points.** Between a kept and a removed word the cut is the timeline frame boundary
//! nearest the midpoint of the gap between them (a tie takes the later boundary), when it lies
//! inside the gap (it then never lies inside either word). A gap shorter than a frame holds
//! none: it cuts at the boundary nearest the later word's start. Source times map to the
//! timeline through the clip's `sourceIn` and `speed`, exactly. A removed run that reaches the
//! clip's first (last) shown word removes from the clip's start (to its end). A kept piece
//! shorter than a frame (at a clip edge, or between two removals) is removed with them: a
//! split leaves at least a frame on each side.
//!
//! **Ops.** `item.split` at each point, right to left, so every split cuts the clip's left part
//! (its id): the right part made at the `k`th point (1-based, left to right) is `$cut<k>`. A
//! clip in a link group splits each member strictly containing the point (by at least a frame)
//! too (`$cut<k>_<j>`), and the right parts are linked (`$link<k>`), as `split_linked` does.
//! Then `item.delete` (ripple) of each removed piece, right to left; deleting a piece deletes
//! its link group's members.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::analysis::{Transcript, WordRange, clip_span, echo, words_within};
use crate::compose::Composed;
use crate::compose::transcript_captions::clip_relative;
use crate::error::CoreError;
use crate::model::{Item, Project};
use crate::ops::util::{item_index, members};
use crate::ops::{DeleteMode, ItemDelete, ItemLink, ItemSplit, Op};
use crate::time::{Rational, frame_duration, overflow};

/// What the ranges name: the words to remove, or the words to keep (the rest is removed).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PaperMode {
    Cut,
    Keep,
}

/// The frame boundary nearest `x` on a timeline of `rate` (a tie takes the later one).
pub(crate) fn nearest_frame(x: Rational, rate: Rational) -> Result<Rational, CoreError> {
    // x × rate = n / d (d > 0); the boundary is floor((2n + d) / 2d) / rate.
    let n = i128::from(x.num()) * i128::from(rate.num());
    let d = i128::from(x.den()) * i128::from(rate.den());
    let k = (2 * n + d).div_euclid(2 * d);
    let num = k * i128::from(rate.den());
    Rational::new(i64::try_from(num).map_err(|_| overflow())?, rate.num())
}

/// The cut between words `prev` and `next` of `t` (module docs), on the timeline.
fn cut_between(
    item: &Item,
    t: &Transcript,
    prev: u32,
    next: u32,
    rate: Rational,
) -> Result<Rational, CoreError> {
    let at = |ms: u64| item.start.checked_add(clip_relative(item, ms)?);
    let g0 = at(t.words[prev as usize].end_ms)?;
    let g1 = at(t.words[next as usize].start_ms)?;
    let mid = g0.checked_add(g1)?.checked_div(Rational::from_int(2))?;
    let f = nearest_frame(mid, rate)?;
    if g0 <= f && f <= g1 {
        Ok(f)
    } else {
        nearest_frame(g1, rate)
    }
}

/// Whether shown word `k` is removed.
fn removed(
    t: &Transcript,
    k: u32,
    ranges: &[WordRange],
    mode: PaperMode,
    no_fillers: bool,
) -> bool {
    let named = ranges.iter().any(|r| r.first <= k && k <= r.last);
    let filler = no_fillers && t.words[k as usize].filler;
    filler
        || match mode {
            PaperMode::Cut => named,
            PaperMode::Keep => !named,
        }
}

/// The timeline intervals to remove, in order, merged, and none closer than a frame to another
/// or to a clip edge it does not reach. Each with its removed words (`[first, last]`).
fn removals(
    item: &Item,
    t: &Transcript,
    shown: WordRange,
    gone: &[bool],
    rate: Rational,
) -> Result<Vec<(Rational, Rational, [u32; 2])>, CoreError> {
    let (start, end) = (item.start, item.start.checked_add(item.duration)?);
    let frame = frame_duration(rate)?;
    let mut out: Vec<(Rational, Rational, [u32; 2])> = Vec::new();
    let mut k = 0usize;
    while k < gone.len() {
        if !gone[k] {
            k += 1;
            continue;
        }
        let a = k;
        while k < gone.len() && gone[k] {
            k += 1;
        }
        let (first, last) = (shown.first + a as u32, shown.first + k as u32 - 1);
        let left = if first == shown.first {
            start
        } else {
            cut_between(item, t, first - 1, first, rate)?
        };
        let right = if last == shown.last {
            end
        } else {
            cut_between(item, t, last, last + 1, rate)?
        };
        let mut left = left.clamp(start, end);
        let mut right = right.clamp(start, end);
        if left.checked_sub(start)? < frame {
            left = start;
        }
        if end.checked_sub(right)? < frame {
            right = end;
        }
        match out.last_mut() {
            Some(prev) if left.checked_sub(prev.1)? < frame => {
                prev.1 = prev.1.max(right);
                prev.2[1] = last;
            }
            _ => out.push((left, right, [first, last])),
        }
    }
    out.retain(|(l, r, _)| l < r);
    Ok(out)
}

/// Ops removing words of clip `clip` by its transcript `t` (module docs): `Cut` removes the
/// words `ranges` name, `Keep` every shown word they do not; `no_fillers` also removes every
/// filler word the clip shows. Each range is checked against the words the clip shows
/// (`WORD_RANGE_INVALID`, [`crate::analysis::check_range`]); `Keep` with no range is `INVALID_REQUEST`. Nothing
/// to remove is no op, `echo.outcome` `noop` (owner question 8 (a)). `echo` is
/// `{clip, mode, ranges, removed, outcome?}`: each range's [`echo`], and each removed piece's
/// `{words: [first, last], timeline: [from, to]}`.
pub fn paper_edit(
    project: &Project,
    clip: &str,
    t: &Transcript,
    ranges: &[WordRange],
    mode: PaperMode,
    no_fillers: bool,
) -> Result<Composed, CoreError> {
    let run = || -> Result<Composed, CoreError> {
        let (ti, i) = item_index(project, clip)?;
        let item = &ti.get(project).items[i];
        let window = clip_span(item)?;
        if mode == PaperMode::Keep && ranges.is_empty() {
            return Err(CoreError::new(
                "INVALID_REQUEST",
                format!("keeping no words would remove all of clip {clip}"),
            )
            .with_details(json!({ "clip": clip }))
            .with_fix("name the words to keep, or delete the clip (fin item delete)"));
        }
        let echoes = ranges
            .iter()
            .map(|r| echo(t, *r, Some(item)))
            .collect::<Result<Vec<_>, CoreError>>()?;
        let rate = project.timelines[ti.timeline].rate;
        let pieces = match words_within(t, window) {
            Some(shown) => {
                let gone: Vec<bool> = (shown.first..=shown.last)
                    .map(|k| removed(t, k, ranges, mode, no_fillers))
                    .collect();
                removals(item, t, shown, &gone, rate)?
            }
            None => Vec::new(),
        };
        let mode_name = match mode {
            PaperMode::Cut => "cut",
            PaperMode::Keep => "keep",
        };
        let listed: Vec<Value> = pieces
            .iter()
            .map(|(l, r, w)| json!({ "words": w, "timeline": [l, r] }))
            .collect();
        let mut echoed = json!({ "clip": clip, "mode": mode_name, "ranges": echoes,
                                 "removed": listed });
        if pieces.is_empty() {
            echoed["outcome"] = json!("noop");
            return Ok(Composed {
                ops: Vec::new(),
                echo: echoed,
            });
        }
        let ops = cut_ops(project, item, &pieces, rate)?;
        Ok(Composed { ops, echo: echoed })
    };
    run().map_err(|e| crate::apply::hint_not_found(e, project))
}

/// The splits and ripple deletes removing `pieces` from `item` (module docs).
fn cut_ops(
    project: &Project,
    item: &Item,
    pieces: &[(Rational, Rational, [u32; 2])],
    rate: Rational,
) -> Result<Vec<Op>, CoreError> {
    let (start, end) = (item.start, item.start.checked_add(item.duration)?);
    let frame = frame_duration(rate)?;
    let mut points: Vec<Rational> = pieces
        .iter()
        .flat_map(|(l, r, _)| [*l, *r])
        .filter(|p| start < *p && *p < end)
        .collect();
    points.dedup();
    let mut ops: Vec<Op> = Vec::new();
    for (k, at) in points.iter().enumerate().rev() {
        let n = k + 1;
        let mut rights = Vec::new();
        for (j, member) in members(project, &item.id)?.into_iter().enumerate() {
            let (mt, mi) = item_index(project, &member)?;
            let m = &mt.get(project).items[mi];
            let m_end = m.start.checked_add(m.duration)?;
            let inside = m.start.checked_add(frame)? <= *at && at.checked_add(frame)? <= m_end;
            if j > 0 && !inside {
                continue;
            }
            let id = if j == 0 {
                format!("$cut{n}")
            } else {
                format!("$cut{n}_{j}")
            };
            ops.push(
                ItemSplit {
                    item: member,
                    offset: at.checked_sub(m.start)?,
                    id: id.clone(),
                }
                .into(),
            );
            rights.push(id);
        }
        if rights.len() > 1 {
            ops.push(
                ItemLink {
                    items: rights,
                    id: format!("$link{n}"),
                }
                .into(),
            );
        }
    }
    for (l, _, _) in pieces.iter().rev() {
        let piece = match points.iter().position(|p| p == l) {
            Some(k) => format!("$cut{}", k + 1),
            None => item.id.clone(),
        };
        ops.push(
            ItemDelete {
                item: piece,
                mode: DeleteMode::Ripple,
            }
            .into(),
        );
    }
    Ok(ops)
}

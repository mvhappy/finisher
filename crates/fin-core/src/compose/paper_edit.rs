//! `compose::paper_edit` (plan 8C Decision 22, review focus 6): a clip edited by its transcript.
//! Words are cut (or kept) by range; the clip is split where people expect a cut, inside the
//! silence between words, on a frame boundary, and the removed pieces are deleted with ripple,
//! all in one transaction.
//!
//! **Cut points.** Between a kept and a removed word the cut is the timeline frame boundary
//! nearest the midpoint of the gap between them (a tie takes the later boundary), when it lies
//! inside the gap (it then never lies inside either word). A gap shorter than a frame holds
//! none: it cuts at the boundary nearest the later word's start. Source times map to the
//! timeline through the clip's `sourceIn` and `speed`, exactly.
//!
//! **Clip edges.** In `keep` mode a removed run that reaches the clip's first (last) shown
//! word removes from the clip's start (to its end). In `cut` mode (fillers included) it stops
//! at the frame boundary nearest that word's own start (end): the lead-in before the first
//! word and the tail after the last stay (owner to confirm, plan 8C Task 19 review S4). Either
//! way a kept piece shorter than a frame (at a clip edge, or between two removals) is removed
//! with them: a split leaves at least a frame on each side.
//!
//! **Ops** ([`super::paper_cut`]): `item.split` at each point and `item.delete` (ripple) of
//! each removed piece, right to left, so every split cuts the clip's left part (its id): the
//! right part made at the `k`th point (1-based, left to right) is `$cut<k>`. A clip in a link
//! group keeps its members in sync (see there).

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::analysis::{Transcript, WordRange, clip_span, echo, words_within};
use crate::compose::Composed;
use crate::compose::paper_cut::cut_ops;
use crate::compose::transcript_captions::clip_relative;
use crate::error::CoreError;
use crate::model::{Item, Project};
use crate::ops::util::item_index;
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
    mode: PaperMode,
    rate: Rational,
) -> Result<Vec<(Rational, Rational, [u32; 2])>, CoreError> {
    let at = |ms: u64| item.start.checked_add(clip_relative(item, ms)?);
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
            match mode {
                PaperMode::Keep => start,
                PaperMode::Cut => nearest_frame(at(t.words[first as usize].start_ms)?, rate)?,
            }
        } else {
            cut_between(item, t, first - 1, first, rate)?
        };
        let right = if last == shown.last {
            match mode {
                PaperMode::Keep => end,
                PaperMode::Cut => nearest_frame(at(t.words[last as usize].end_ms)?, rate)?,
            }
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
                removals(item, t, shown, &gone, mode, rate)?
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

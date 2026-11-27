//! `compose::paper_edit` (plan 8C Decision 22, review focus 6): a clip edited by its transcript.
//! Words are cut (or kept) by range; the clip is split where people expect a cut, inside the
//! silence between words, on a frame boundary, and the removed pieces are closed on its track
//! and its members' (`track.closeRange`), all in one transaction.
//!
//! **Cut points.** Between a kept and a removed word the cut is the timeline frame boundary
//! nearest the midpoint of the gap between them (a tie takes the later boundary), when it lies
//! inside the gap (it then never lies inside either word). A gap shorter than a frame holds
//! none: it cuts at the boundary nearest the later word's start. Source times map to the
//! timeline through the clip's `sourceIn` and `speed`, exactly.
//!
//! **Clip edges.** In `keep` mode a removed run whose edge word is the clip's first (last)
//! shown word and one `keep` does not name removes from the clip's start (to its end).
//! Otherwise (`cut` mode, and a filler `no_fillers` removes in either mode) it stops at the
//! frame boundary nearest that word's own start (end): the lead-in before the first word and
//! the tail after the last stay (owner, 2026-11-25; #736). Either
//! way a kept piece shorter than a frame (at a clip edge, or between two removals) is removed
//! with them: a split leaves at least a frame on each side.
//!
//! **Ops** ([`super::paper_cut`]): per followed track (the clip's, and each member's of its link
//! group), right to left, an `item.split` at a removed piece's start where an item strictly
//! contains it (the right part made for the `g`th piece, 1-based, left to right, is `$cut<g>`
//! on the clip's track), then a `track.closeRange` of the piece (see there).
//!
//! **Left behind** (#728 O4, 2026-11-27). The edit never infers which other tracks follow: a
//! caption names no clip, and one caption track may serve clips on several tracks. Its echo
//! names instead each caption track it leaves behind (`leftBehind`): a track of the clip's
//! timeline no member is on, holding captions whose `source` cites the transcript read (`art`),
//! with those of them ending after the first removed piece starts (they may no longer match).
//! The rule is the artifact's, not the clip's: a caption names no clip, so captions of another
//! clip of the same asset are named even where that clip did not move, and captions of a clip
//! of another asset are not, even where the edit shifted it (a later clip on a followed
//! track). Captions citing an older transcript of the same asset are not named either (fin-core
//! has no artifact index); nor is a music bed on a track no member is on, which nothing ties to
//! the clip.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::analysis::{ArtifactRef, Transcript, WordRange, clip_span, echo, words_within};
use crate::compose::Composed;
use crate::compose::paper_cut::cut_ops;
use crate::compose::transcript_captions::clip_relative;
use crate::error::CoreError;
use crate::model::{Item, ItemBody, Project};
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

/// How shown word `k` goes: kept, removed by the cut rule (a named word in `cut`, or a filler),
/// or removed as a word `keep` does not name (only these reach a clip edge, #736).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Gone {
    Kept,
    Cut,
    Unnamed,
}

/// How shown word `k` goes.
fn removed(
    t: &Transcript,
    k: u32,
    ranges: &[WordRange],
    mode: PaperMode,
    no_fillers: bool,
) -> Gone {
    let named = ranges.iter().any(|r| r.first <= k && k <= r.last);
    match mode {
        PaperMode::Keep if !named => Gone::Unnamed,
        PaperMode::Cut if named => Gone::Cut,
        _ if no_fillers && t.words[k as usize].filler => Gone::Cut,
        _ => Gone::Kept,
    }
}

/// The timeline intervals to remove, in order, merged, and none closer than a frame to another
/// or to a clip edge it does not reach. Each with its removed words (`[first, last]`).
fn removals(
    item: &Item,
    t: &Transcript,
    shown: WordRange,
    gone: &[Gone],
    rate: Rational,
) -> Result<Vec<(Rational, Rational, [u32; 2])>, CoreError> {
    let at = |ms: u64| item.start.checked_add(clip_relative(item, ms)?);
    let (start, end) = (item.start, item.start.checked_add(item.duration)?);
    let frame = frame_duration(rate)?;
    let mut out: Vec<(Rational, Rational, [u32; 2])> = Vec::new();
    let mut k = 0usize;
    while k < gone.len() {
        if gone[k] == Gone::Kept {
            k += 1;
            continue;
        }
        let a = k;
        while k < gone.len() && gone[k] != Gone::Kept {
            k += 1;
        }
        let (first, last) = (shown.first + a as u32, shown.first + k as u32 - 1);
        let left = if first == shown.first {
            match gone[a] {
                Gone::Unnamed => start,
                _ => nearest_frame(at(t.words[first as usize].start_ms)?, rate)?,
            }
        } else {
            cut_between(item, t, first - 1, first, rate)?
        };
        let right = if last == shown.last {
            match gone[k - 1] {
                Gone::Unnamed => end,
                _ => nearest_frame(at(t.words[last as usize].end_ms)?, rate)?,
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
        // A clip off the frame grid: snapped to its edge, a removal may fall under a frame,
        // which no close takes.
        if left < right && right.checked_sub(left)? < frame {
            return Err(CoreError::new(
                "INVALID_REQUEST",
                format!("the cut {left} to {right} is shorter than a frame"),
            )
            .with_details(json!({ "reason": "cutUnderFrame", "words": [first, last],
                                  "timeline": [left, right] }))
            .with_fix("cut or keep more words, or move the clip onto the frame grid"));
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

/// The caption tracks of timeline `timeline` the edit leaves behind (module docs): each track
/// not `followed` with its captions citing `art` that end after `from`, in track order.
fn left_behind(
    project: &Project,
    timeline: usize,
    followed: &[String],
    art: &str,
    from: Rational,
) -> Result<Vec<Value>, CoreError> {
    let mut out = Vec::new();
    for track in &project.timelines[timeline].tracks {
        if followed.contains(&track.id) {
            continue;
        }
        let mut captions = Vec::new();
        for it in &track.items {
            let ItemBody::Caption { block } = &it.body else {
                continue;
            };
            let cites = block.source.as_ref().is_some_and(|s| s.artifact == art);
            if cites && it.start.checked_add(it.duration)? > from {
                captions.push(it.id.clone());
            }
        }
        if !captions.is_empty() {
            out.push(json!({ "track": track.id, "captions": captions }));
        }
    }
    Ok(out)
}

/// Ops removing words of clip `clip` by its transcript `t` (artifact `art`; module docs): `Cut`
/// removes the words `ranges` name, `Keep` every shown word they do not; `no_fillers` also
/// removes every filler word the clip shows. Each range is checked against the words the clip
/// shows (`WORD_RANGE_INVALID`, [`crate::analysis::check_range`]); `Keep` with no range is
/// `INVALID_REQUEST`. Nothing to remove is no op, `echo.outcome` `noop` (owner question 8 (a)).
/// `echo` is
/// `{clip, mode, ranges, removed, tracks, leftBehind, outcome?}`: each range's [`echo`], each
/// removed piece's `{words: [first, last], timeline: [from, to]}`, the tracks the pieces are
/// closed on and the caption tracks left behind, `{track, captions}` (none of either for a
/// noop).
pub fn paper_edit(
    project: &Project,
    clip: &str,
    t: &Transcript,
    art: &ArtifactRef,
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
                let gone: Vec<Gone> = (shown.first..=shown.last)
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
                                 "removed": listed, "tracks": [], "leftBehind": [] });
        if pieces.is_empty() {
            echoed["outcome"] = json!("noop");
            return Ok(Composed {
                ops: Vec::new(),
                echo: echoed,
            });
        }
        let (ops, tracks) = cut_ops(project, item, &pieces, rate)?;
        let behind = left_behind(project, ti.timeline, &tracks, &art.to_string(), pieces[0].0)?;
        echoed["tracks"] = json!(tracks);
        echoed["leftBehind"] = json!(behind);
        Ok(Composed { ops, echo: echoed })
    };
    run().map_err(|e| crate::apply::hint_not_found(e, project))
}

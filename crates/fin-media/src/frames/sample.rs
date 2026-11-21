//! Which original frames a feed holds (plan 6B-2 Decision 16: times through `frame_at`'s
//! nearest-frame rule, spec §10.2).
//!
//! - **Times:** one feed frame per requested time, in the order given: the frame `frame_at`
//!   shows there (a time past the source shows its last frame, reported `out_of_range`).
//! - **Stride:** original frames `0, n, 2n, …`: `⌈frames / n⌉` of them.
//! - **Rate:** times `start + k/fps` for `k = 0, 1, …` while they are before the end: the
//!   range's end or the **video track's** end, whichever is first (review S1: not
//!   `MediaInfo.duration`, the longest track, which an audio track can outlast the video by),
//!   each through `frame_at`; `start` is the range's start, else 0. A range is only taken with
//!   a rate (a stride counts presented frames, which the host cannot place in time before
//!   decoding; a time list names its own times).
//!
//! The host plans the count from the probe ([`sample_count`]: `MediaInfo.video.frames` and
//! `duration`, which has no video-track end, so a rate's count is an upper bound); the worker
//! takes that count from the params and samples its own table ([`sample_frames`]): exactly the
//! count for times and strides, at most it for a rate, which ends at the table's end. A table
//! that disagrees with the plan is `PLAN_MISMATCH {reason: frames}`.
//!
//! **Out-of-range times are reported** (spec §10.2; [`out_of_range`]): a requested time outside
//! the video shows its first or last frame and is counted, and a rate's planned times past the
//! video's end are counted (and not sampled): the feed's `outOfRange` (`FramesResult` carries no
//! warnings, so the count is the report). A rate that keeps none is refused, `JOB_PARAMS_INVALID
//! {field: sample, reason: pastVideoEnd, videoEnd}` (spec §17 keeps `SOURCE_OUT_OF_RANGE` a
//! warning).

use fin_core::{CoreError, Rational};
use serde_json::json;

use super::{MAX_FEED_FRAMES, limit};
use crate::jobs::{FramesRange, FramesSample};
use crate::sample::{SampleTable, frame_at};

/// One feed frame: the original frame and its pts in seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FeedSample {
    /// Index into the original's `SampleTable::frames`.
    pub index: usize,
    pub pts: Rational,
    /// The requested time was outside the source (`frame_at`'s `out_of_range`).
    pub out_of_range: bool,
}

fn frames_limit(n: u128) -> CoreError {
    limit(
        "frameFeedFrames",
        format!("a frame feed holds at most {MAX_FEED_FRAMES} frames, not {n}"),
        n.min(u64::MAX as u128) as u64,
        MAX_FEED_FRAMES as u64,
    )
}

fn bounded(n: u128) -> Result<u32, CoreError> {
    if n > MAX_FEED_FRAMES as u128 {
        return Err(frames_limit(n));
    }
    Ok(n as u32)
}

/// `⌈(end − start) × fps⌉` for `end > start`, else 0, in 128-bit integers.
fn rate_count(start: Rational, end: Rational, fps: Rational) -> u128 {
    if end <= start || !fps.is_positive() {
        return 0;
    }
    // (end − start) = (en·sd − sn·ed) / (ed·sd); × fps = fn / fd.
    let (sn, sd) = (start.num() as i128, start.den() as i128);
    let (en, ed) = (end.num() as i128, end.den() as i128);
    let (fnum, fden) = (fps.num() as i128, fps.den() as i128);
    // Past 128 bits the count is far past the limit (a numerator) or rounds to the same
    // (a denominator, saturated).
    let Some(num) = ((en * sd - sn * ed) as u128).checked_mul(fnum as u128) else {
        return u128::MAX;
    };
    let den = ((ed * sd) as u128).saturating_mul(fden as u128);
    num.div_ceil(den)
}

/// The feed frames `sample` (within `range`, rates only) selects from a source of
/// `source_frames` presented frames and `duration` seconds (module docs). `MEDIA_LIMIT
/// {limit: frameFeedFrames}` past [`MAX_FEED_FRAMES`]. The params' own checks
/// ([`crate::jobs::FramesParams::check`]) come first.
pub fn sample_count(
    sample: &FramesSample,
    range: Option<&FramesRange>,
    source_frames: u64,
    duration: Rational,
) -> Result<u32, CoreError> {
    match sample {
        FramesSample::Times { times } => bounded(times.len() as u128),
        FramesSample::Stride { every_frames } => {
            bounded((source_frames as u128).div_ceil((*every_frames).max(1) as u128))
        }
        FramesSample::Rate { fps } => {
            let start = range.map_or(Rational::zero(), |r| r.start);
            let end = range.map_or(duration, |r| r.end.min(duration));
            bounded(rate_count(start, end, *fps))
        }
    }
}

fn mismatch(message: String, planned: u32, table: usize) -> CoreError {
    CoreError::new("PLAN_MISMATCH", message)
        .with_details(json!({ "reason": "frames", "planned": planned, "table": table }))
}

fn at(table: &SampleTable, s: Rational) -> FeedSample {
    let f = frame_at(table, s);
    FeedSample {
        index: f.index,
        pts: table.pts_seconds(f.index),
        out_of_range: f.out_of_range,
    }
}

/// The feed frames of `sample` on `table` for a planned `count` (module docs): `count` of
/// them, or for a rate the planned times before the video's end. `PLAN_MISMATCH {reason:
/// frames}` when the planned count does not fit the table (a stride past its last frame, a
/// time list of another length, a rate planned short of the table's own count);
/// `JOB_PARAMS_INVALID {field: sample, reason: pastVideoEnd}` when a rate's every time is past
/// the video's end.
pub fn sample_frames(
    table: &SampleTable,
    sample: &FramesSample,
    range: Option<&FramesRange>,
    count: u32,
) -> Result<Vec<FeedSample>, CoreError> {
    match sample {
        FramesSample::Times { times } => {
            if times.len() != count as usize {
                return Err(mismatch(
                    format!("{count} frames planned for {} times", times.len()),
                    count,
                    table.len(),
                ));
            }
            Ok(times.iter().map(|&t| at(table, t)).collect())
        }
        FramesSample::Stride { every_frames } => {
            let n = (*every_frames).max(1) as usize;
            if table.len().div_ceil(n) != count as usize {
                return Err(mismatch(
                    format!(
                        "{count} frames planned at a stride of {n}; the source presents {}",
                        table.len()
                    ),
                    count,
                    table.len(),
                ));
            }
            Ok((0..count as usize)
                .map(|k| {
                    let index = k * n;
                    FeedSample {
                        index,
                        pts: table.pts_seconds(index),
                        out_of_range: false,
                    }
                })
                .collect())
        }
        FramesSample::Rate { fps } => {
            let start = range.map_or(Rational::zero(), |r| r.start);
            let video_end = Rational::new(table.end_ticks().max(0), table.timescale() as i64)
                .map_err(|e| mismatch(e.message, count, table.len()))?;
            let end = range.map_or(video_end, |r| r.end.min(video_end));
            let n = rate_count(start, end, *fps);
            if n > count as u128 {
                return Err(mismatch(
                    format!("{count} frames planned at {fps} fps; the video holds {n}"),
                    count,
                    table.len(),
                ));
            }
            if n == 0 {
                return Err(CoreError::new(
                    "JOB_PARAMS_INVALID",
                    format!(
                        "params.sample: every planned time is past the video's end at {video_end} s"
                    ),
                )
                .with_details(json!({
                    "field": "sample",
                    "reason": "pastVideoEnd",
                    "videoEnd": video_end.to_string(),
                }))
                .with_fix("ask for a range that starts before the video's end"));
            }
            let step = Rational::from_int(1)
                .checked_div(*fps)
                .map_err(|_| mismatch("a rate of 0".into(), count, table.len()))?;
            let mut out = Vec::with_capacity(n as usize);
            for k in 0..n as i64 {
                let t = Rational::from_int(k)
                    .checked_mul(step)
                    .and_then(|o| start.checked_add(o))
                    .map_err(|e| mismatch(e.message, count, table.len()))?;
                out.push(at(table, t));
            }
            Ok(out)
        }
    }
}

/// The requested times a feed of `planned` frames did not show from inside the video (spec
/// §10.2): the sampled ones out of range (shown as the first or last frame) plus the planned
/// ones a rate did not sample past the video's end.
pub fn out_of_range(planned: u32, samples: &[FeedSample]) -> u32 {
    let shown = samples.iter().filter(|s| s.out_of_range).count() as u32;
    planned.saturating_sub(samples.len() as u32) + shown
}

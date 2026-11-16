//! The sample table and the sampling rule (spec §10.2): one function, [`frame_at`], decides
//! which source frame every consumer (preview, `fin look`, QA, export) shows at a source time;
//! [`frame_pair_at`], beside it, the two frames a blended clip mixes (6D Decision 26).

use std::cmp::Ordering;
use std::ops::Range;

use fin_core::{CoreError, Rational};
use serde_json::json;

use crate::media_corrupt;

/// One frame in presentation order: `pts` in `timescale` ticks after edit lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FrameEntry {
    pub pts: i64,
    /// The sample's composition time in the media, before edit lists (`pts` without one). An
    /// edit that repeats media presents one `ct` at several `pts`.
    pub ct: i64,
    pub duration: u32,
    pub keyframe: bool,
    /// The sample's index in decode order (its index in the track's sample list).
    pub decode_index: u32,
    pub offset: u64,
    pub size: u32,
}

/// A sync sample in decode order with its composition time in the media, including sync
/// samples that edit lists leave out of the presented frames: a decoder may have to start
/// there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SyncPoint {
    pub decode_index: u32,
    pub ct: i64,
}

/// A video track's presented frames sorted by `pts` (strictly increasing), and its sync
/// samples in decode order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SampleTable {
    timescale: u32,
    frames: Vec<FrameEntry>,
    sync: Vec<SyncPoint>,
}

impl SampleTable {
    /// The table of `frames` (any order; sorted here), whose sync points are its keyframes.
    /// `MEDIA_CORRUPT` for a zero timescale, no frames, or two frames at one pts. A decode
    /// index may appear twice (an edit list that repeats media).
    pub fn new(timescale: u32, frames: Vec<FrameEntry>) -> Result<SampleTable, CoreError> {
        let sync = frames
            .iter()
            .filter(|f| f.keyframe)
            .map(|f| SyncPoint {
                decode_index: f.decode_index,
                ct: f.ct,
            })
            .collect();
        SampleTable::with_sync(timescale, frames, sync)
    }

    /// As [`SampleTable::new`] with the sync points given (an edit list may drop a keyframe
    /// that a presented frame still decodes from).
    pub fn with_sync(
        timescale: u32,
        mut frames: Vec<FrameEntry>,
        mut sync: Vec<SyncPoint>,
    ) -> Result<SampleTable, CoreError> {
        if timescale == 0 {
            return Err(media_corrupt("the track's timescale is 0", json!("mdhd")));
        }
        if frames.is_empty() {
            return Err(media_corrupt(
                "the video track presents no frames",
                json!("stbl"),
            ));
        }
        if let Some(f) = frames
            .iter()
            .find(|f| f.pts.checked_add(i64::from(f.duration)).is_none())
        {
            return Err(media_corrupt(
                "a frame's end overflows",
                json!({ "pts": f.pts, "decodeIndex": f.decode_index }),
            ));
        }
        frames.sort_by_key(|f| f.pts);
        if let Some(w) = frames.windows(2).find(|w| w[0].pts == w[1].pts) {
            return Err(media_corrupt(
                format!("two frames share presentation time {} ticks", w[0].pts),
                json!({ "pts": w[0].pts, "decodeIndex": [w[0].decode_index, w[1].decode_index] }),
            ));
        }
        sync.sort_by_key(|s| s.decode_index);
        sync.dedup_by_key(|s| s.decode_index);
        Ok(SampleTable {
            timescale,
            frames,
            sync,
        })
    }

    pub fn timescale(&self) -> u32 {
        self.timescale
    }

    /// Presented frames, sorted by `pts`.
    pub fn frames(&self) -> &[FrameEntry] {
        &self.frames
    }

    pub fn sync(&self) -> &[SyncPoint] {
        &self.sync
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }

    /// Never true: a table has at least one frame.
    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    /// The presentation time of frame `i` in seconds.
    pub fn pts_seconds(&self, i: usize) -> Rational {
        Rational::new(self.frames[i].pts, self.timescale as i64).expect("timescale > 0")
    }

    /// The end of the last frame in ticks (fits: checked at construction).
    pub fn end_ticks(&self) -> i64 {
        let last = self.frames[self.frames.len() - 1];
        last.pts + last.duration as i64
    }
}

/// The frame shown at a source time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FrameAt {
    /// Index into [`SampleTable::frames`].
    pub index: usize,
    /// The time is before the first frame's pts, or at or after the last frame's end (spec
    /// §10.2: the first or last frame is shown and `SOURCE_OUT_OF_RANGE` reported).
    pub out_of_range: bool,
}

/// Spec §10.2: frame `i` owns `(m(i−1), m(i)]` with `m(i) = (pts(i) + pts(i+1)) / 2`; ties go
/// to the earlier frame; before the first midpoint the first frame, after the last the last
/// frame (`out_of_range` when `s` is before pts(0) or at/after the last frame's end). `s` is
/// in seconds; every comparison is exact (`2·s·timescale` against `pts(i) + pts(i+1)` in
/// 128-bit integers, `s` never rounded). O(log n).
pub fn frame_at(table: &SampleTable, s: Rational) -> FrameAt {
    let frames = &table.frames;
    let ts = table.timescale as i128;
    let (num, den) = (s.num() as i128, s.den() as i128);
    // s ≤ m(i)  ⇔  2·num·ts ≤ (pts(i) + pts(i+1))·den   (den > 0)
    let lhs = 2 * num * ts;
    let at_or_before_mid =
        |i: usize| lhs <= (frames[i].pts as i128 + frames[i + 1].pts as i128) * den;
    // The first i in 0..n−1 with s ≤ m(i), else the last frame: `at_or_before_mid` is
    // monotone (false then true) because pts strictly increase.
    let (mut lo, mut hi) = (0usize, frames.len() - 1);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if at_or_before_mid(mid) {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    let scaled = num * ts; // s in ticks × den
    let before = scaled.cmp(&(frames[0].pts as i128 * den)) == Ordering::Less;
    let after = scaled.cmp(&(table.end_ticks() as i128 * den)) != Ordering::Less;
    FrameAt {
        index: lo,
        out_of_range: before || after,
    }
}

/// The two frames around a source time (6D Decision 26, frame blending): `a` the last frame
/// with `pts ≤ s`, `b` the next, `w = (s − pts(a)) / (pts(b) − pts(a))` exactly. One frame
/// alone (`a = b`, `w = 0`) when `s` is exactly a frame's pts, at or past the last frame's pts,
/// or before the first: then `a` is the frame [`frame_at`] shows, so drawing it is drawing
/// without blending. Whenever `a ≠ b`, [`frame_at`]'s frame is one of the two. With a clip's
/// source range `[in, out)` ([`frame_pair_at`]'s `range`) and `s` inside it, also one frame
/// when the pair would reach outside it: `a` (the last frame inside, which [`frame_at`] shows
/// only up to the midpoint) when `b`'s pts is at or past `out`; `b` (the first frame inside,
/// which [`frame_at`] shows only past the midpoint) when `a`'s pts is before `in`; and
/// [`frame_at`]'s frame when both are outside (no frame's pts falls in the range).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FramePairAt {
    /// Indices into [`SampleTable::frames`]; `b` is `a` or `a + 1`.
    pub a: usize,
    pub b: usize,
    /// `b`'s weight, in `[0, 1)`: 0 when `a = b`.
    pub w: Rational,
    /// As [`FrameAt::out_of_range`].
    pub out_of_range: bool,
}

impl FramePairAt {
    /// The weight as the compositors take it, converted once from the exact `w`
    /// ([`Rational::to_f64`], then rounded to `f32`; IEEE-754 steps, the same on every
    /// platform).
    pub fn weight(&self) -> f32 {
        self.w.to_f64() as f32
    }
}

fn gcd(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// `num / den` (`0 < num < den`) as a reduced [`Rational`]; when the reduced parts pass 64
/// bits (a time with a denominator near `i64::MAX` on a 90 kHz track), both are shifted right
/// together until they fit, and the numerator is then clamped to `1 … d − 1`, so the weight
/// stays strictly between 0 and 1 (a pair always mixes, never collapses to `b` or to a weight
/// of 0 with `a ≠ b`): off by less than 2⁻⁶⁰ relative, far below the `f32` it becomes.
fn ratio(num: u128, den: u128) -> Rational {
    let g = gcd(num, den).max(1);
    let (mut n, mut d) = (num / g, den / g);
    while d > i64::MAX as u128 {
        n >>= 1;
        d >>= 1;
    }
    let d = d.max(2);
    let n = n.clamp(1, d - 1);
    Rational::new(n as i64, d as i64).expect("a positive denominator")
}

/// The pair of frames around source time `s` (see [`FramePairAt`]), kept inside the clip's
/// source range `[in, out)` when there is one (6D Decision 26, owner amendment 2026-11-15 and
/// Owner question 14: `Layer.source.in` / `.out`): while `s` is in the range, a pair reaching
/// a frame before `in` or at or past `out` draws the frame inside alone, so a cut in the
/// source just outside the range never ghosts into the clip's first or last frames. Outside
/// the range (a transition's handles: past `out` on the outgoing side, before `in` on the
/// incoming one) the pair is the unbounded one, since handle footage is shown deliberately.
/// Every comparison is exact (`s·timescale` against `pts` in 128-bit integers). O(log n).
pub fn frame_pair_at(
    table: &SampleTable,
    s: Rational,
    range: Option<Range<Rational>>,
) -> FramePairAt {
    let frames = &table.frames;
    let ts = table.timescale as i128;
    let den = s.den() as i128;
    // s in ticks × den.
    let scaled = s.num() as i128 * ts;
    let at = |i: usize| frames[i].pts as i128 * den;
    // The number of frames with pts ≤ s.
    let k = frames.partition_point(|f| f.pts as i128 * den <= scaled);
    let nearest = frame_at(table, s);
    let out_of_range = nearest.out_of_range;
    let single = |i: usize| FramePairAt {
        a: i,
        b: i,
        w: Rational::zero(),
        out_of_range,
    };
    if k == 0 {
        return single(0);
    }
    let a = k - 1;
    if a + 1 == frames.len() || at(a) == scaled {
        return single(a);
    }
    // pts(i) against a bound `x`: pts(i)·x.den against x.num·timescale (x.den > 0).
    let cmp = |i: usize, x: Rational| {
        (frames[i].pts as i128 * x.den() as i128).cmp(&(x.num() as i128 * ts))
    };
    if let Some(r) = range.filter(|r| r.contains(&s)) {
        let before = cmp(a, r.start) == Ordering::Less;
        let past = cmp(a + 1, r.end) != Ordering::Less;
        match (before, past) {
            (true, true) => return single(nearest.index),
            (true, false) => return single(a + 1),
            (false, true) => return single(a),
            (false, false) => {}
        }
    }
    let (num, span) = (scaled - at(a), at(a + 1) - at(a));
    FramePairAt {
        a,
        b: a + 1,
        w: ratio(num as u128, span as u128),
        out_of_range,
    }
}

/// The decode index of the sync sample a decoder must start from to output presented frame
/// `i`: the last sync sample at or before the frame in decode order, or the one before it
/// when the frame is a leading picture of an open GOP (it precedes that sync sample in
/// composition time, so it references the previous GOP). Compared in media composition time,
/// so edit lists (one that repeats media too) do not change the answer. 0 when no sync sample
/// precedes it.
pub fn decode_start(table: &SampleTable, i: usize) -> usize {
    let f = table.frames[i];
    let sync = &table.sync;
    let k = sync.partition_point(|s| s.decode_index <= f.decode_index);
    if k == 0 {
        return 0;
    }
    let at = sync[k - 1];
    if f.ct < at.ct && at.decode_index != f.decode_index {
        return if k >= 2 {
            sync[k - 2].decode_index as usize
        } else {
            0
        };
    }
    at.decode_index as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `ratio` keeps `0 < w < 1` (so `a ≠ b` always has a weight and never `b` alone) even when
    /// the reduced parts pass 64 bits and are shifted: `2⁶³ / (2⁶³ + 1)` would shift to 1, and
    /// `1 / (2⁶⁴ + 1)` to 0.
    #[test]
    fn ratio_stays_inside_the_open_interval() {
        let one = Rational::from_int(1);
        for (num, den) in [
            (1u128 << 63, (1u128 << 63) + 1),
            (1, (1u128 << 64) + 1),
            ((1u128 << 90) - 1, 1u128 << 90),
            (1, 3),
            (2, 4),
        ] {
            let w = ratio(num, den);
            assert!(w.is_positive() && w < one, "{num}/{den}: {w}");
        }
        assert_eq!(ratio(2, 4), Rational::new(1, 2).unwrap());
    }
}

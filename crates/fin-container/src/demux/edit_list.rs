//! Edit lists (`elst` v0/v1) applied to presentation times (spec §10.2): frames entirely
//! outside an edit are dropped; a frame the edit's start cuts keeps its pts clamped to that
//! start. Empty edits move the media later. Only `media_rate` 1 is supported.

use fin_core::CoreError;
use fin_media::{FrameEntry, SyncPoint};
use mp4_atom::Elst;

use super::reader::{BoxHeader, check_count, decode, full_box_count};
use super::table::Sample;
use crate::error::{corrupt, limit, unsupported_container};

/// Edits per track: presenting is O(edits × samples), so a hostile edit list is capped.
const MAX_EDITS: u64 = 1024;

/// One edit: a duration in movie ticks (0 in the last edit: to the end of the media), and its
/// media time in media ticks (`None` for an empty edit).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Edit {
    pub duration: u64,
    pub media_time: Option<i64>,
}

/// The edits of an `elst` body, after checking its count against its size.
pub(crate) fn parse(body: &[u8], h: &BoxHeader) -> Result<Vec<Edit>, CoreError> {
    let entry = if body.first() == Some(&1) { 20 } else { 12 };
    let count = full_box_count(body, h)? as u64;
    if count > MAX_EDITS {
        return Err(limit("maxEdits", count, MAX_EDITS));
    }
    check_count(body, 8, count, entry, h)?;
    let elst = decode::<Elst>(body, h)?;
    elst.entries
        .iter()
        .map(|e| {
            if e.media_rate.integer() != 1 || e.media_rate.decimal() != 0 {
                return Err(unsupported_container(
                    "mp4",
                    "an edit list with a media rate other than 1",
                ));
            }
            Ok(Edit {
                duration: e.segment_duration,
                media_time: e.media_time.map(|t| t as i64),
            })
        })
        .collect()
}

/// `movie` ticks in media ticks, rounded down.
fn to_media(movie: u64, media_ts: u32, movie_ts: u32) -> i64 {
    (movie as u128 * media_ts as u128 / movie_ts.max(1) as u128).min(i64::MAX as u128) as i64
}

/// The media intervals the edits present: `(presentation start, media start, media end)` in
/// media ticks (`i64::MAX` for an open end).
fn spans(edits: &[Edit], media_ts: u32, movie_ts: u32) -> Vec<(i64, i64, i64)> {
    let mut out = Vec::new();
    let mut movie = 0u64;
    for (k, e) in edits.iter().enumerate() {
        if let Some(mt) = e.media_time {
            let len = match (e.duration, k + 1 == edits.len()) {
                (0, true) => i64::MAX,
                (d, _) => to_media(d, media_ts, movie_ts),
            };
            out.push((
                to_media(movie, media_ts, movie_ts),
                mt,
                mt.saturating_add(len),
            ));
        }
        movie = movie.saturating_add(e.duration);
    }
    out
}

/// What one candidate sample of an edit gives.
enum Visit {
    /// It ends before the edit starts.
    Before,
    /// `(sample index, pts, end)`.
    Frame(u32, i64, i64),
    Overflow,
}

/// The candidate samples of one edit in composition order: binary search over `order`
/// (sample indices sorted by composition time) for those starting in
/// `[edit start − longest composition length, edit end)`. `ends` holds each sample's composition
/// end (by sample index).
fn shown<'a>(
    samples: &'a [Sample],
    order: &'a [u32],
    ends: &'a [i64],
    longest: i64,
    (at, mt, end): (i64, i64, i64),
) -> impl Iterator<Item = Visit> + 'a {
    let lo = order.partition_point(|&i| samples[i as usize].ct() < mt.saturating_sub(longest));
    let hi = order.partition_point(|&i| samples[i as usize].ct() < end);
    order[lo..hi.max(lo)].iter().map(move |&i| {
        let (s, ce) = (&samples[i as usize], ends[i as usize]);
        if ce <= mt {
            return Visit::Before;
        }
        let pts = s
            .ct()
            .max(mt)
            .checked_sub(mt)
            .and_then(|d| at.checked_add(d));
        let stop = ce.min(end).checked_sub(mt).and_then(|d| at.checked_add(d));
        match pts.zip(stop) {
            Some((p, e)) => Visit::Frame(i, p, e),
            None => Visit::Overflow,
        }
    })
}

/// The presented frames (sorted by pts, durations from one pts to the next, the last frame's
/// to its end) and the sync samples with their composition times. Frames are counted against
/// `max` before any is stored (an edit list can repeat the media 1,024 times), and every
/// sample looked at against `2 × max` (one very long sample widens each edit's window):
/// `MEDIA_LIMIT` past either, `MEDIA_CORRUPT` when a presentation time overflows.
pub(crate) fn present(
    samples: &[Sample],
    edits: &[Edit],
    media_ts: u32,
    movie_ts: u32,
    max: u64,
) -> Result<(Vec<FrameEntry>, Vec<SyncPoint>), CoreError> {
    // Without an edit list, pts is the composition time itself (negative ones included).
    let first = samples.iter().map(Sample::ct).min().unwrap_or(0);
    let spans = match edits.is_empty() {
        true => vec![(first, first, i64::MAX)],
        false => spans(edits, media_ts, movie_ts),
    };
    let mut order: Vec<u32> = (0..samples.len() as u32).collect();
    order.sort_by_key(|&i| (samples[i as usize].ct(), i));
    // A frame ends where the next one in composition order starts (MEDIAIO-3: with VFR and
    // B-frames its decode duration is not its composition length), the last after its duration.
    let mut ends = vec![0i64; samples.len()];
    for (k, &i) in order.iter().enumerate() {
        let s = &samples[i as usize];
        ends[i as usize] = match order.get(k + 1) {
            Some(&j) => samples[j as usize].ct(),
            None => s.ct() + i64::from(s.duration),
        };
    }
    let longest = order
        .iter()
        .map(|&i| ends[i as usize].saturating_sub(samples[i as usize].ct()))
        .max()
        .unwrap_or(0);
    let overflow = || corrupt("an edit list moves a frame past the time range", 0, "elst");
    let (mut count, mut work) = (0u64, 0u64);
    for &span in &spans {
        for v in shown(samples, &order, &ends, longest, span) {
            work += 1;
            if work > max.saturating_mul(2) {
                return Err(limit("maxEditWork", work, max.saturating_mul(2)));
            }
            match v {
                Visit::Before => {}
                Visit::Overflow => return Err(overflow()),
                Visit::Frame(..) => {
                    count += 1;
                    if count > max {
                        return Err(limit("maxPresentedFrames", count, max));
                    }
                }
            }
        }
    }
    let mut frames: Vec<(FrameEntry, i64)> = Vec::with_capacity(count as usize);
    for &span in &spans {
        for v in shown(samples, &order, &ends, longest, span) {
            let Visit::Frame(i, pts, stop) = v else {
                continue;
            };
            let s = &samples[i as usize];
            let f = FrameEntry {
                pts,
                ct: s.ct(),
                duration: 0,
                keyframe: s.key,
                decode_index: i,
                offset: s.offset,
                size: s.size,
            };
            frames.push((f, stop));
        }
    }
    frames.sort_by_key(|(f, _)| f.pts);
    let n = frames.len();
    for k in 0..n {
        let next = if k + 1 < n {
            frames[k + 1].0.pts
        } else {
            frames[k].1
        };
        frames[k].0.duration = next
            .saturating_sub(frames[k].0.pts)
            .clamp(0, u32::MAX as i64) as u32;
    }
    let sync = samples
        .iter()
        .enumerate()
        .filter(|(_, s)| s.key)
        .map(|(i, s)| SyncPoint {
            decode_index: i as u32,
            ct: s.ct(),
        })
        .collect();
    Ok((frames.into_iter().map(|(f, _)| f).collect(), sync))
}

/// One presented run of an audio track, in samples at its rate: output frames
/// `at..at + (to − from)` are the decoded samples `from..to`, counted from the first decoded
/// sample (priming included). Runs come in presentation order and never overlap in output;
/// output frames no run covers are silence (an empty edit).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioRun {
    pub at: u64,
    pub from: u64,
    pub to: u64,
}

/// An audio track's presentation after its edit list (readiness audit MEDIAIO-1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AudioTiming {
    /// The edits with media in them, in samples.
    pub runs: Vec<AudioRun>,
    /// The first run's media start in samples (the encoder delay); without a run, the first
    /// edit with media's media time.
    pub priming: u64,
    /// Where the presentation ends, in samples: after the last edit, an empty one included
    /// (its silence is presented too). At most `i64::MAX`.
    pub frames: u64,
}

/// The presentation of an audio track of `ticks` media ticks at `rate` under `edits` (not empty).
///
/// Every presentation position is the edit list's movie time from its origin, rounded down to
/// a sample once: a run starts where its edit does and never outlasts it, so rounding never
/// accumulates and the whole presentation is within one sample of the edit list's length. Each
/// edit's media is clamped to the track; an edit with none left, or an empty one, presents
/// silence (its time passes). Two edits that meet in the media can round to one run ending
/// past the next one's start (by less than a movie tick plus a media tick): the first is cut
/// where the next starts, so it does not read as going back. A presentation position past
/// `i64` is `MEDIA_CORRUPT`.
pub(crate) fn audio_timing(
    ticks: u64,
    edits: &[Edit],
    media_ts: u32,
    movie_ts: u32,
    rate: u32,
) -> Result<AudioTiming, CoreError> {
    let overflow = || corrupt("an audio edit list presents past the time range", 0, "elst");
    let (rate, media_ts, movie_ts) = (
        u128::from(rate),
        u128::from(media_ts.max(1)),
        u128::from(movie_ts.max(1)),
    );
    let ticks = u128::from(ticks);
    let total = (ticks * rate / media_ts).min(u64::MAX as u128) as u64;
    // A position in the presentation: within `i64`, as the duration it becomes must be.
    let position = |n: u128| {
        u64::try_from(n)
            .ok()
            .filter(|&n| n <= i64::MAX as u64)
            .ok_or_else(overflow)
    };
    let (mut runs, mut movie, mut frames, mut first) = (Vec::new(), 0u128, 0u64, None);
    for (k, e) in edits.iter().enumerate() {
        let at = position(movie * rate / movie_ts)?;
        // At most 1,024 edits of `u64` ticks: no `u128` overflow.
        movie += u128::from(e.duration);
        let end = position(movie * rate / movie_ts)?;
        let Some(mt) = e.media_time else {
            frames = frames.max(end);
            continue;
        };
        let from = (mt.max(0) as u128 * rate / media_ts).min(u128::from(total)) as u64;
        first.get_or_insert(from);
        // A last edit of duration 0 runs to the end of the media.
        let open = e.duration == 0 && k + 1 == edits.len();
        let len = match open {
            true => total - from,
            false => (end - at).min(total - from),
        };
        let stop = position(u128::from(at) + u128::from(len))?;
        frames = frames.max(stop).max(end);
        if len > 0 {
            runs.push(AudioRun {
                at,
                from,
                to: from + len,
            });
        }
    }
    // Rounding the movie and the media apart: at most a movie tick and a media tick of samples.
    let slack = (rate.div_ceil(movie_ts) + rate.div_ceil(media_ts)) as u64;
    for k in 1..runs.len() {
        let next = runs[k].from;
        let r = &mut runs[k - 1];
        if r.from < next && next < r.to && r.to - next <= slack {
            r.to = next;
        }
    }
    let priming = runs.first().map(|r| r.from).or(first).unwrap_or(0);
    Ok(AudioTiming {
        runs,
        priming,
        frames,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ticks_of(samples: &[Sample]) -> u64 {
        samples.iter().map(|s| u64::from(s.duration)).sum()
    }

    /// MEDIAIO-4: 1,024 edits that each present all of a track of 2.2 M samples of `u32::MAX`
    /// ticks sum past `i64` (a panic in debug builds and a wrapped length in release ones,
    /// when the lengths were summed): `MEDIA_CORRUPT`.
    #[test]
    fn audio_presentation_past_i64_is_corrupt() {
        let s = Sample::checked(0, 0, u32::MAX, 1, 0, true).unwrap();
        let samples = vec![s; 2_200_000];
        let total: u64 = samples.iter().map(|s| u64::from(s.duration)).sum();
        let edits = vec![
            Edit {
                duration: total,
                media_time: Some(0),
            };
            MAX_EDITS as usize
        ];
        let e = audio_timing(ticks_of(&samples), &edits, 1, 1, 1).unwrap_err();
        assert_eq!(e.code, "MEDIA_CORRUPT", "{e:?}");
        // One such edit is fine.
        let t = audio_timing(ticks_of(&samples), &edits[..1], 1, 1, 1).unwrap();
        assert_eq!(
            t.runs,
            [AudioRun {
                at: 0,
                from: 0,
                to: total
            }]
        );
    }

    /// Review of 0479509c (finding 2): 1,000 one-tick edits at movie timescale 1,001 over media
    /// at 44,100 ticks read at 48,000 Hz. Rounding each run's media ends on its own made runs
    /// longer than their intervals, and pushing each after the one before drifted the whole
    /// presentation to 48,000 frames. Runs stay inside their intervals, and the presentation
    /// ends where the edit list does (1,000/1,001 s, 47,952.05 frames) to within one sample.
    #[test]
    fn rounding_never_drifts_the_presentation() {
        let s = |k: i64| Sample::checked(k * 1024, 0, 1024, 1, 0, true).unwrap();
        let samples: Vec<Sample> = (0..150).map(s).collect();
        let edits: Vec<Edit> = (0..1000)
            .map(|k| Edit {
                duration: 1,
                media_time: Some(8 + 147 * k),
            })
            .collect();
        let t = audio_timing(ticks_of(&samples), &edits, 44_100, 1001, 48_000).unwrap();
        assert_eq!(t.runs.len(), 1000);
        assert_eq!(t.frames, 47_952);
        for (k, r) in t.runs.iter().enumerate() {
            let (start, end) = (k as u64 * 48_000 / 1001, (k as u64 + 1) * 48_000 / 1001);
            assert!(r.at == start && r.at + (r.to - r.from) <= end, "{k}: {r:?}");
        }
        let shown: u64 = t.runs.iter().map(|r| r.to - r.from).sum();
        assert!(shown.abs_diff(47_952) <= 1, "{shown}");
    }

    /// Edit intervals that meet in the media meet in the samples too, whatever the rounding:
    /// contiguous media is never refused as going back (`audioEditOrder`).
    #[test]
    fn contiguous_edits_stay_in_media_order() {
        let s = |k: i64| Sample::checked(k * 1024, 0, 1024, 1, 0, true).unwrap();
        let samples: Vec<Sample> = (0..150).map(s).collect();
        // 10 movie ticks at 1,001 are 440.56… media ticks at 44,100: the second edit's media
        // starts at 440 ticks, sample 478.91…, where the first one's interval ends at 479.52….
        let edits = [
            Edit {
                duration: 10,
                media_time: Some(0),
            },
            Edit {
                duration: 10,
                media_time: Some(440),
            },
        ];
        let t = audio_timing(ticks_of(&samples), &edits, 44_100, 1001, 48_000).unwrap();
        assert!(
            t.runs.windows(2).all(|w| w[1].from >= w[0].to),
            "{:?}",
            t.runs
        );
        assert_eq!(t.frames, 20 * 48_000 / 1001);
    }
}

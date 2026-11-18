//! VAD post-processing (plan 8C Task 10, Decision 7): Silero's per-window speech probabilities
//! become speech regions ([`regions`]), and the regions become the chunks the recogniser and
//! the aligner work on ([`chunks`]).
//!
//! **Regions** follow Silero VAD's own `get_speech_timestamps` (v5, MIT; read as a reference,
//! nothing copied), with the numbers Decision 7 names and Task 10 confirms as Silero's
//! defaults ([`VadParams::default`]): 512-sample windows at 16 kHz (32 ms each), speech starts
//! at the first window with `p ≥ 0.5` and, once started, ends only after a run of windows with
//! `p < 0.35` (the hysteresis: a window in between neither starts nor ends anything) that lasts
//! at least 100 ms, measured from the run's first window to a later window's start; the region
//! ends where that run began. A region of at most 250 ms is dropped; one still open at the end
//! runs to the end of the input. Each region is then padded by 30 ms on both sides, and when the
//! pause between two regions is shorter than two pads it is split between them at its middle
//! (rounded down to whole ms), so regions never overlap.
//!
//! **Chunks** hold at most [`MAX_CHUNK_MS`] (30,000 ms exactly, which Task 8's windows rely on).
//! Regions closer together than that are one chunk, from the first region's start to the last
//! one's end; a longer run of regions is cut at its **longest pause** (ties: the pause nearest
//! the run's middle, then the earlier), and each side again, until every chunk fits. A single
//! region longer than a chunk is cut inside, at the start of the window with the lowest speech
//! probability among those that leave the first side between half a chunk and a chunk and, for
//! a region at most twice a chunk, the rest between half a chunk and a chunk (ties: the later
//! window). So every piece of a cut region, its last included, is at least half a chunk: flat
//! probabilities cut it into near-full chunks and a balanced tail, never into windows.
//!
//! **Determinism (A0).** Probabilities are compared as given (`f32`); every time is integer ms
//! (a window is exactly 32 ms; the input's end is its last sample's millisecond, rounded up).

use fin_core::CoreError;

pub use crate::ctc::{Chunk, MAX_CHUNK_MS};

/// Silero's input rate.
pub const SAMPLE_RATE_HZ: u64 = 16_000;
/// Samples per Silero window at 16 kHz.
pub const WINDOW_SAMPLES: u64 = 512;
/// Milliseconds per window (512 samples at 16 kHz).
pub const WINDOW_MS: u64 = 32;
/// The largest [`VadParams`] duration [`regions`] accepts (10 minutes): far past any useful
/// value, and small enough that no sum or product of the regions' times overflows.
pub const MAX_PARAM_MS: u64 = 600_000;

/// `ANALYSIS_FAILED {stage: "vad"}`.
fn failed(message: impl Into<String>) -> CoreError {
    CoreError::new("ANALYSIS_FAILED", format!("vad: {}", message.into()))
        .with_detail("stage", "vad")
}

/// The post-processing's numbers (Decision 7; Silero's defaults).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VadParams {
    /// A window with at least this probability starts speech.
    pub threshold: f32,
    /// Below this, a window counts towards the silence that ends speech.
    pub neg_threshold: f32,
    /// A region must be longer than this.
    pub min_speech_ms: u64,
    /// The silence that ends a region lasts at least this.
    pub min_silence_ms: u64,
    /// Added to both sides of each region.
    pub speech_pad_ms: u64,
}

impl Default for VadParams {
    /// 0.5 / 0.35, 250 ms, 100 ms, 30 ms.
    fn default() -> Self {
        VadParams {
            threshold: 0.5,
            neg_threshold: 0.35,
            min_speech_ms: 250,
            min_silence_ms: 100,
            speech_pad_ms: 30,
        }
    }
}

/// A speech region of the input, ms, `start_ms < end_ms`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    pub start_ms: u64,
    pub end_ms: u64,
}

/// How many windows Silero answers for `total_samples` samples: one per started window (the last
/// one zero-padded).
pub fn windows_for_samples(total_samples: u64) -> u64 {
    total_samples.div_ceil(WINDOW_SAMPLES)
}

/// The input's duration in ms: its last sample's millisecond, rounded up (as Task 8's windows
/// and the transcript's validation count it).
pub fn duration_ms(total_samples: u64) -> u64 {
    total_samples.div_ceil(SAMPLE_RATE_HZ / 1_000)
}

fn check_probs(probs: &[f32], total_samples: u64) -> Result<(), CoreError> {
    let want = windows_for_samples(total_samples);
    if probs.len() as u64 != want {
        return Err(failed(format!(
            "{} probabilities for {total_samples} samples ({want} windows)",
            probs.len()
        )));
    }
    if let Some(i) = probs.iter().position(|p| !(0.0..=1.0).contains(p)) {
        return Err(failed(format!(
            "probability {} of window {i} is not in [0, 1]",
            probs[i]
        )));
    }
    Ok(())
}

/// The speech regions of an input of `total_samples` samples from Silero's probabilities, one
/// per window ([`windows_for_samples`]); the module docs give the rule. A wrong count, a
/// probability that is not in [0, 1], inconsistent params or a duration param over
/// [`MAX_PARAM_MS`] are `ANALYSIS_FAILED {stage: "vad"}`.
pub fn regions(
    probs: &[f32],
    total_samples: u64,
    params: &VadParams,
) -> Result<Vec<Region>, CoreError> {
    check_probs(probs, total_samples)?;
    let VadParams {
        threshold,
        neg_threshold,
        min_speech_ms,
        min_silence_ms,
        speech_pad_ms,
    } = *params;
    if !(0.0..=1.0).contains(&threshold) || !(0.0..=threshold).contains(&neg_threshold) {
        return Err(failed(format!(
            "thresholds {threshold} / {neg_threshold} are not 0 ≤ neg ≤ threshold ≤ 1"
        )));
    }
    if [min_speech_ms, min_silence_ms, speech_pad_ms]
        .iter()
        .any(|&ms| ms > MAX_PARAM_MS)
    {
        return Err(failed(format!(
            "params {min_speech_ms} / {min_silence_ms} / {speech_pad_ms} ms exceed \
             {MAX_PARAM_MS} ms"
        )));
    }
    let end_ms = duration_ms(total_samples);
    let per_ms = SAMPLE_RATE_HZ / 1_000;
    // Raw regions, as Silero finds them (window starts are whole ms: 32 ms each).
    let mut raw: Vec<(u64, u64)> = Vec::new();
    let mut open: Option<u64> = None;
    let mut quiet_from: Option<u64> = None;
    for (i, &p) in probs.iter().enumerate() {
        let at = WINDOW_MS * i as u64;
        if p >= threshold {
            quiet_from = None;
            if open.is_none() {
                open = Some(at);
                continue;
            }
        }
        if let (true, Some(start)) = (p < neg_threshold, open) {
            let from = *quiet_from.get_or_insert(at);
            if at - from < min_silence_ms {
                continue;
            }
            if from - start > min_speech_ms {
                raw.push((start, from));
            }
            open = None;
            quiet_from = None;
        }
    }
    if let Some(start) = open {
        // Silero compares the samples left with the minimum (both in samples).
        if total_samples > (start + min_speech_ms) * per_ms {
            raw.push((start, end_ms));
        }
    }
    // Padding: the outer sides by the pad, a pause shorter than two pads split at its middle.
    let mut out: Vec<Region> = raw
        .iter()
        .map(|&(start_ms, end_ms)| Region { start_ms, end_ms })
        .collect();
    let n = out.len();
    for i in 0..n {
        if i == 0 {
            out[0].start_ms = out[0].start_ms.saturating_sub(speech_pad_ms);
        }
        if i + 1 < n {
            let pause = out[i + 1].start_ms - out[i].end_ms;
            let (grow, shrink) = if pause < 2 * speech_pad_ms {
                (pause / 2, pause / 2)
            } else {
                (speech_pad_ms, speech_pad_ms)
            };
            out[i].end_ms += grow;
            out[i + 1].start_ms -= shrink;
        } else {
            out[i].end_ms = (out[i].end_ms + speech_pad_ms).min(end_ms);
        }
    }
    Ok(out)
}

/// The chunks of `regions` (as [`regions`] gives them: ordered, disjoint) of at most `max_ms`
/// each (`0 < max_ms ≤` [`MAX_CHUNK_MS`]); `probs` are the probabilities they came from, read
/// only to cut a region longer than `max_ms`. The module docs give the rule.
pub fn chunks(regions: &[Region], probs: &[f32], max_ms: u64) -> Result<Vec<Chunk>, CoreError> {
    if max_ms == 0 || max_ms > MAX_CHUNK_MS {
        return Err(failed(format!(
            "a chunk of at most {max_ms} ms is outside (0, {MAX_CHUNK_MS}]"
        )));
    }
    for (k, r) in regions.iter().enumerate() {
        if r.start_ms >= r.end_ms || (k > 0 && regions[k - 1].end_ms > r.start_ms) {
            return Err(failed(format!(
                "region {k} {}..{} ms is empty, overlaps or precedes region {}",
                r.start_ms,
                r.end_ms,
                k.saturating_sub(1)
            )));
        }
    }
    let mut out = Vec::new();
    // Ranges of regions still to place, last first, so they come off in time order.
    let mut todo: Vec<(usize, usize)> = Vec::new();
    if !regions.is_empty() {
        todo.push((0, regions.len()));
    }
    while let Some((a, b)) = todo.pop() {
        let (start, end) = (regions[a].start_ms, regions[b - 1].end_ms);
        if end - start <= max_ms {
            out.push(Chunk {
                start_ms: start,
                end_ms: end,
            });
        } else if b - a == 1 {
            split_region(regions[a], probs, max_ms, &mut out)?;
        } else {
            let k = longest_pause(&regions[a..b]) + a;
            todo.push((k, b));
            todo.push((a, k));
        }
    }
    Ok(out)
}

/// The index (≥ 1) of the region after the longest pause (ties: nearest the middle, then the
/// earlier).
fn longest_pause(rs: &[Region]) -> usize {
    let twice_mid = rs[0].start_ms + rs[rs.len() - 1].end_ms;
    let key = |k: usize| {
        let (a, b) = (rs[k - 1].end_ms, rs[k].start_ms);
        (b - a, core::cmp::Reverse((a + b).abs_diff(twice_mid)))
    };
    (1..rs.len()).fold(1, |best, k| if key(k) > key(best) { k } else { best })
}

/// Cuts one region longer than `max_ms` (the module docs give the rule).
fn split_region(
    r: Region,
    probs: &[f32],
    max_ms: u64,
    out: &mut Vec<Chunk>,
) -> Result<(), CoreError> {
    let mut start = r.start_ms;
    while r.end_ms - start > max_ms {
        let len = r.end_ms - start;
        // The first side between half a chunk (at least 1 ms) and a chunk; within two chunks,
        // the rest between half a chunk and a chunk too (`end - max ≤ start + max` and
        // `start + half ≤ end - half` as `len > max ≥ 2·half`, so the range is never empty).
        let half = (max_ms / 2).max(1);
        let min_side = start + half;
        let (lo, hi) = if len <= 2 * max_ms {
            (
                (r.end_ms - max_ms).max(min_side),
                (start + max_ms).min(r.end_ms - half),
            )
        } else {
            (min_side, start + max_ms)
        };
        // Windows whose start lies in [lo, hi].
        let (first, last) = (lo.div_ceil(WINDOW_MS), hi / WINDOW_MS);
        let cut = if first <= last {
            if last as usize >= probs.len() {
                return Err(failed(format!(
                    "no probability for window {last} of a region to {} ms",
                    r.end_ms
                )));
            }
            let quietest = (first..=last).fold(first, |best, i| {
                if probs[i as usize] <= probs[best as usize] {
                    i
                } else {
                    best
                }
            });
            quietest * WINDOW_MS
        } else {
            lo + (hi - lo) / 2
        };
        out.push(Chunk {
            start_ms: start,
            end_ms: cut,
        });
        start = cut;
    }
    out.push(Chunk {
        start_ms: start,
        end_ms: r.end_ms,
    });
    Ok(())
}

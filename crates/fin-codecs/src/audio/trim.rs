//! The reader's sample trim (6C plan Task 12, Decision 22; readiness audit MEDIAIO-1): what a
//! track presents, as runs of decoded samples at output positions ([`AudioRun`]). Samples before
//! a run (the priming), between runs (an edit cut) and after the last (the padding) are dropped;
//! output no run covers (an empty edit, before the first run or between two) is silence, handed
//! out in pieces of at most [`MAX_SILENCE`] frames, so a long delay never makes one big buffer.
//! The decode runs forward once: runs must not go back in the media.

use std::collections::VecDeque;

use fin_container::AudioRun;
use fin_core::CoreError;
use serde_json::json;

/// The most frames of silence handed out at once.
pub(super) const MAX_SILENCE: u64 = 8192;

#[derive(Debug)]
pub(super) struct Trim {
    runs: VecDeque<AudioRun>,
    /// The decoded chunk being handed out (interleaved) and its frames already used.
    held: Vec<f32>,
    used: usize,
    channels: usize,
    /// The decoded position of the next unused frame.
    pos: u64,
    /// Frames handed out.
    out: u64,
}

impl Default for Trim {
    /// Everything decoded is presented.
    fn default() -> Self {
        Trim::span(0, None)
    }
}

impl Trim {
    /// Drops `skip` frames, then passes `left` frames (all of them for `None`).
    pub(super) fn span(skip: u64, left: Option<u64>) -> Trim {
        let to = left.map_or(u64::MAX, |l| skip.saturating_add(l));
        Trim::from_runs(vec![AudioRun {
            at: 0,
            from: skip,
            to,
        }])
    }

    fn from_runs(runs: Vec<AudioRun>) -> Trim {
        Trim {
            runs: runs.into_iter().filter(|r| r.to > r.from).collect(),
            held: Vec::new(),
            used: 0,
            channels: 1,
            pos: 0,
            out: 0,
        }
    }

    /// The runs of an MP4 track: `UNSUPPORTED_CONTAINER {reason: audioEditOrder}` when one
    /// starts before the end of the one before it in the media (a repeat or a reordering).
    pub(super) fn runs(runs: &[AudioRun]) -> Result<Trim, CoreError> {
        if runs.windows(2).any(|w| w[1].from < w[0].to) {
            return Err(CoreError::new(
                "UNSUPPORTED_CONTAINER",
                "cannot read this container: an audio edit list that repeats or goes back in the \
                 media",
            )
            .with_details(json!({ "format": "mp4", "reason": "audioEditOrder" }))
            .with_fix("re-export the file so its audio plays straight through"));
        }
        Ok(Trim::from_runs(runs.to_vec()))
    }

    /// The frames the runs hand out, silence included (for runs of an MP4 track).
    pub(super) fn presented(runs: &[AudioRun]) -> u64 {
        runs.last()
            .map_or(0, |r| r.at.saturating_add(r.to - r.from))
    }

    /// Holds the next decoded chunk; the one before must have been used up ([`Trim::pop`]).
    pub(super) fn push(&mut self, pcm: Vec<f32>, channels: usize) {
        debug_assert_eq!(self.remaining(), 0);
        self.held = pcm;
        self.used = 0;
        self.channels = channels.max(1);
    }

    /// Drops the chunk held (after an error).
    pub(super) fn clear(&mut self) {
        self.held.clear();
        self.used = 0;
    }

    fn remaining(&self) -> u64 {
        (self.held.len() / self.channels - self.used) as u64
    }

    /// The next frames to hand out from the chunk held: silence before a run's output position,
    /// else the run's samples; `None` once the chunk is used up.
    pub(super) fn pop(&mut self) -> Option<Vec<f32>> {
        let n = self.channels;
        loop {
            let rem = self.remaining();
            if rem == 0 {
                return None;
            }
            let Some(r) = self.runs.front().copied() else {
                // Past the last run: padding.
                self.pos += rem;
                self.used += rem as usize;
                return None;
            };
            if self.pos >= r.to {
                self.runs.pop_front();
                continue;
            }
            if self.pos < r.from {
                let skip = (r.from - self.pos).min(rem);
                self.pos += skip;
                self.used += skip as usize;
                continue;
            }
            let target = r.at + (self.pos - r.from);
            if target > self.out {
                let k = (target - self.out).min(MAX_SILENCE);
                self.out += k;
                return Some(vec![0.0; k as usize * n]);
            }
            let take = (r.to - self.pos).min(rem) as usize;
            let v = self.held[self.used * n..(self.used + take) * n].to_vec();
            self.used += take;
            self.pos += take as u64;
            self.out += take as u64;
            if self.pos >= r.to {
                self.runs.pop_front();
            }
            return Some(v);
        }
    }

    /// Everything presented has been handed out.
    pub(super) fn done(&self) -> bool {
        self.runs.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every piece `t` hands out for mono `pcm` pushed in chunks of `sizes`.
    fn run(mut t: Trim, pcm: &[f32], sizes: &[usize]) -> Vec<f32> {
        let (mut out, mut at) = (Vec::new(), 0);
        for &k in sizes {
            t.push(pcm[at..at + k].to_vec(), 1);
            at += k;
            while let Some(p) = t.pop() {
                assert!(!p.is_empty() && p.len() as u64 <= MAX_SILENCE.max(k as u64));
                out.extend(p);
            }
        }
        out
    }

    #[test]
    fn trim_skips_priming_and_stops_at_the_presented_length() {
        let pcm: Vec<f32> = (0..10).map(|i| i as f32).collect();
        // Mono: frames 0..10 in chunks of 4, 4, 2.
        let t = Trim::span(3, Some(5));
        assert_eq!(run(t, &pcm, &[4, 4, 2]), vec![3.0, 4.0, 5.0, 6.0, 7.0]);
        let mut t = Trim::span(3, Some(5));
        for k in [4, 4] {
            t.push(pcm[..k].to_vec(), 1);
            while t.pop().is_some() {}
        }
        assert!(t.done());
    }

    #[test]
    fn runs_pad_silence_and_cut_the_media() {
        let pcm: Vec<f32> = (1..=20).map(|i| i as f32).collect();
        let r = |at, from, to| AudioRun { at, from, to };
        // Silence 0..3, frames 2..5 at 3..6, silence 6..8, frames 10..12 at 8..10.
        let runs = [r(3, 2, 5), r(8, 10, 12)];
        let t = Trim::runs(&runs).unwrap();
        let want = [0., 0., 0., 3., 4., 5., 0., 0., 11., 12.];
        assert_eq!(run(t, &pcm, &[7, 6, 7]), want);
        assert_eq!(Trim::presented(&runs), 10);
        // A long delay comes out in bounded pieces.
        let t = Trim::runs(&[r(3 * MAX_SILENCE + 1, 0, 2)]).unwrap();
        let out = run(t, &pcm, &[20]);
        assert_eq!(out.len() as u64, 3 * MAX_SILENCE + 3);
        assert_eq!(&out[out.len() - 2..], &[1.0, 2.0]);
        // Back in the media is refused.
        let e = Trim::runs(&[r(0, 5, 8), r(3, 7, 9)]).unwrap_err();
        assert_eq!(e.details["reason"], "audioEditOrder");
    }
}

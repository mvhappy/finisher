//! An item's source reads and its stretch path ([`super::item`]): the read checks (RENDER-2),
//! and the WSOLA run of an item whose speed is not 1, with the buffers the mixer's pool lends
//! it ([`crate::mix::pool`]).

use fin_core::{CoreError, Rational};

use crate::channels::Canonical;
use crate::mix::PcmSource;
use crate::mix::SourceLayout;
use crate::mix::pool::{Pool, Sizes, StretchBufs};
use crate::stretch::{FRAME, HOP};
use crate::time::range_end;
use crate::{Stereo, Wsola};

pub(super) fn internal(message: &str) -> CoreError {
    CoreError::new("INTERNAL", message.to_string())
}

/// Checks a source's answer (its own layout, exactly `frames` frames) and makes every NaN or
/// ±inf in it silence (readiness audit RENDER-2: one latched the item's IIR effect state, and
/// then the meter, normalisation and the limiter saw a silent mix), answering how many.
pub(super) fn check_read(
    buf: &mut Canonical,
    layout: SourceLayout,
    frames: usize,
) -> Result<u64, CoreError> {
    let ok = match (&*buf, layout) {
        (Canonical::Mono(m), SourceLayout::Mono) => m.len() == frames,
        (Canonical::Stereo(s), SourceLayout::Stereo) => s.l.len() == frames && s.r.len() == frames,
        _ => false,
    };
    if ok {
        Ok(match buf {
            Canonical::Mono(m) => finite(m),
            Canonical::Stereo(s) => finite(&mut s.l) + finite(&mut s.r),
        })
    } else {
        Err(internal(
            "a PCM source answered with another layout or length than asked",
        ))
    }
}

/// `buf` in `layout` with room for `frames` frames, keeping what it holds when the layout
/// matches.
pub(super) fn reserve_canonical(buf: &mut Canonical, layout: SourceLayout, frames: usize) {
    match (layout, &mut *buf) {
        (SourceLayout::Mono, Canonical::Mono(m)) => m.reserve(frames.saturating_sub(m.len())),
        (SourceLayout::Stereo, Canonical::Stereo(s)) => {
            s.l.reserve(frames.saturating_sub(s.l.len()));
            s.r.reserve(frames.saturating_sub(s.r.len()));
        }
        (SourceLayout::Mono, _) => *buf = Canonical::Mono(Vec::with_capacity(frames)),
        (SourceLayout::Stereo, _) => {
            *buf = Canonical::Stereo(Stereo {
                l: Vec::with_capacity(frames),
                r: Vec::with_capacity(frames),
            })
        }
    }
}

/// The source frames a stretch pushes through WSOLA at a time: a long read (a catch-up) is
/// fed in pieces, its unplayed output dropped between them.
const FEED: usize = 4_096;

/// Zeroes the non-finite samples of `x`, answering how many there were.
fn finite(x: &mut [f32]) -> u64 {
    let mut n = 0;
    for v in x.iter_mut().filter(|v| !v.is_finite()) {
        *v = 0.0;
        n += 1;
    }
    n
}

/// The first source frame of a read of `frames` frames at `rel` frames past `anchor`;
/// `TIME_OVERFLOW` unless the whole range's exclusive end fits an `i64`.
pub(super) fn read_at(anchor: i64, rel: u64, frames: usize) -> Result<i64, CoreError> {
    let at = range_end(anchor, rel)?;
    range_end(at, frames as u64)?;
    Ok(at)
}

/// The stretch path of an item: its WSOLA, the end of the source frames pushed so far
/// (relative to the anchor) and the output frames made but not yet played.
pub(super) struct Stretch {
    pub w: Wsola,
    /// The end of the source frames pushed into `w`, relative to the anchor. A stretch that
    /// starts at grain region `j` starts it at `max(0, c_j − HOP − SEARCH)` (its first read is
    /// from there, `Wsola::from_region`), not at 0: it is a position, not a "has read" flag.
    pub pushed: u64,
    /// Output frames `[base, base + pending.len())` of the item (from its origin).
    pub pending: Stereo,
    pub base: u64,
    feed: Canonical,
    feed_st: Stereo,
    /// Whether the stretcher has asked the pool for buffers (once, at its first render or
    /// priming step, whatever it already holds: `pushed` is no such flag).
    lent: bool,
}

impl Stretch {
    /// A stretch that starts at grain region `region` (output frame `region × HOP` of the item).
    pub fn new(speed: Rational, region: u64) -> Stretch {
        let w = Wsola::from_region(speed, region);
        Stretch {
            pushed: w.pushed(),
            w,
            pending: Stereo::default(),
            base: region * HOP as u64,
            feed: Canonical::Stereo(Stereo::default()),
            feed_st: Stereo::default(),
            lent: false,
        }
    }

    /// The end of the output frames made so far (played or not), from the origin.
    pub fn made(&self) -> u64 {
        self.base + self.pending.len() as u64
    }

    /// The frames the stretcher holds allocated (its window and history count as one).
    pub fn buffered(&self) -> usize {
        self.pending.l.capacity() + self.feed_st.l.capacity() + 1
    }

    /// The most source frames a render of `block` frames reads once the stretcher has caught
    /// up with the block's start: what the block's end needs past what its start needed,
    /// which grows by about HOP × speed per region crossed, plus a frame's slack (an item's
    /// first read, or a region's after `Wsola::from_region`).
    pub fn render_bound(&self, block: usize) -> usize {
        let per_region = self.w.input_needed(2 * HOP as u64) - self.w.input_needed(HOP as u64);
        self.w.input_needed(block as u64) as usize
            + (block / HOP + 2) * (per_region as usize + 1)
            + FRAME
    }

    /// The buffers renders of up to `block` frames and priming steps of up to `step` source
    /// frames fill at most (a pre-roll's pushes keep their output until the effects run it,
    /// at most `step` frames at a time: one chunk's output and a region more).
    pub fn sizes(&self, block: usize, step: usize) -> Sizes {
        let feed = self.render_bound(block).max(step);
        let chunk = feed.min(FEED);
        Sizes {
            feed,
            chunk,
            // A block, the HOP − 1 frames emitted past it, and one chunk's worth of output.
            pending: block + 3 * HOP + self.w.output_len(chunk as u64) as usize,
            history: self.w.history_len(chunk),
        }
    }

    /// Borrows a set of buffers from `pool` once (see `ItemMix::lend`): the pending output
    /// and the WSOLA history move into it, so a stretcher that already holds state (built
    /// `from_region`, warmed or primed) borrows too and nothing it plays changes. The read
    /// buffers hold nothing between calls.
    pub fn lend(&mut self, layout: SourceLayout, pool: &mut Pool) {
        if std::mem::replace(&mut self.lent, true) {
            return;
        }
        let Some(mut b) = pool.take(layout) else {
            return;
        };
        b.pending.l.extend_from_slice(&self.pending.l);
        b.pending.r.extend_from_slice(&self.pending.r);
        std::mem::swap(&mut self.feed, &mut b.feed);
        std::mem::swap(&mut self.feed_st, &mut b.feed_st);
        std::mem::swap(&mut self.pending, &mut b.pending);
        self.w.adopt_history(&mut b.history);
    }

    /// Swaps every buffer with `b`'s (the pool takes them back: see [`crate::mix::pool`]).
    pub fn swap_bufs(&mut self, b: &mut StretchBufs) {
        std::mem::swap(&mut self.feed, &mut b.feed);
        std::mem::swap(&mut self.feed_st, &mut b.feed_st);
        std::mem::swap(&mut self.pending, &mut b.pending);
        self.w.swap_history(&mut b.history);
    }

    /// Pushes source frames `[pushed, upto)` (one read at `anchor + pushed`) through WSOLA in
    /// chunks of at most [`FEED`] frames, dropping the output frames before item frame `keep`
    /// as they come (they are never played), so the pending output stays short whatever the
    /// read's length. WSOLA's output does not depend on how its input is chunked, so neither
    /// the chunking nor the dropping changes a sample. Answers the non-finite source samples
    /// read (made silence before WSOLA sees them, readiness audit RENDER-2).
    pub fn push(
        &mut self,
        src: &mut dyn PcmSource,
        anchor: i64,
        layout: SourceLayout,
        upto: u64,
        keep: u64,
    ) -> Result<u64, CoreError> {
        if upto <= self.pushed {
            return Ok(0);
        }
        let k = usize::try_from(upto - self.pushed)
            .map_err(|_| internal("a stretch read does not fit memory"))?;
        src.read(read_at(anchor, self.pushed, k)?, k, &mut self.feed)?;
        let bad = check_read(&mut self.feed, layout, k)?;
        let mut i = 0;
        while i < k {
            let j = k.min(i + FEED);
            self.feed_st.clear();
            match &self.feed {
                // A mono source is stretched as both channels and read from `l` (Wsola docs).
                Canonical::Mono(m) => {
                    self.feed_st.l.extend_from_slice(&m[i..j]);
                    self.feed_st.r.extend_from_slice(&m[i..j]);
                }
                Canonical::Stereo(s) => {
                    self.feed_st.l.extend_from_slice(&s.l[i..j]);
                    self.feed_st.r.extend_from_slice(&s.r[i..j]);
                }
            }
            self.w.process(&self.feed_st, &mut self.pending);
            self.drop_before(keep);
            i = j;
        }
        self.pushed = upto;
        Ok(bad)
    }

    /// Forgets pending output frames before item frame `keep`.
    pub fn drop_before(&mut self, keep: u64) {
        let ahead = usize::try_from(keep.saturating_sub(self.base)).unwrap_or(usize::MAX);
        let n = ahead.min(self.pending.len());
        if n > 0 {
            self.pending.l.drain(..n);
            self.pending.r.drain(..n);
            self.base += n as u64;
        }
    }

    /// The most output frames, at most `n`, from `rel` whose read pushes at most `cap` source
    /// frames; at least the rest of `rel`'s grain region, which pushes one region's input
    /// whatever `cap` is (`warm_input_max`).
    pub fn warm_frames(&self, rel: u64, n: usize, cap: u64) -> usize {
        let pushes = |k: usize| {
            self.w
                .input_needed(rel + k as u64)
                .saturating_sub(self.pushed)
        };
        if pushes(n) <= cap {
            return n;
        }
        let mut lo = n.min(HOP - (rel % HOP as u64) as usize);
        if pushes(lo) > cap {
            return lo;
        }
        // pushes(lo) ≤ cap < pushes(hi); `input_needed` is monotone.
        let mut hi = n;
        while hi - lo > 1 {
            let mid = lo + (hi - lo) / 2;
            if pushes(mid) <= cap {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        lo
    }

    /// Item output frames `[rel, rel + n)` (from the origin) into `buf` (in the source's
    /// layout, reusing its allocation), answering the non-finite source samples read (made
    /// silence). Calls come in order, the first at the region the stretch starts at; frames
    /// before `rel` not yet played are made and dropped.
    pub fn take(
        &mut self,
        src: &mut dyn PcmSource,
        anchor: i64,
        layout: SourceLayout,
        rel: u64,
        n: usize,
        buf: &mut Canonical,
    ) -> Result<u64, CoreError> {
        let need = self.w.input_needed(rel + n as u64);
        let bad = self.push(src, anchor, layout, need, rel)?;
        assert!(rel >= self.base, "stretch reads come in order");
        self.drop_before(rel);
        assert!(
            self.base == rel && self.pending.len() >= n,
            "WSOLA emitted what input_needed promised"
        );
        let (l, r) = (&self.pending.l[..n], &self.pending.r[..n]);
        reserve_canonical(buf, layout, n);
        match buf {
            Canonical::Mono(m) => {
                m.clear();
                m.extend_from_slice(l);
            }
            Canonical::Stereo(s) => {
                s.clear();
                s.l.extend_from_slice(l);
                s.r.extend_from_slice(r);
            }
        }
        self.drop_before(rel + n as u64);
        Ok(bad)
    }

    /// The source read the next `take` of item frames up to `rel_end` makes: `(first source
    /// frame relative to the anchor, frames)`.
    pub fn read_for(&self, rel_end: u64) -> (u64, u64) {
        let need = self.w.input_needed(rel_end);
        (self.pushed, need.saturating_sub(self.pushed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stretch::SEARCH;

    fn sizes() -> Sizes {
        Sizes {
            feed: 4_096,
            chunk: 4_096,
            pending: 8_192,
            history: 30_000,
        }
    }

    /// Review round 2, and Batch X's `from_region`: a stretcher built at a later grain region
    /// (`pushed = c_j − HOP − SEARCH > 0` before it reads anything) borrows from the pool on
    /// its first lend, keeping what it already holds; a second lend borrows nothing more.
    #[test]
    fn lend_borrows_whatever_the_initial_state() {
        let mut pool = Pool::new([0, 2], [Sizes::default(), sizes()]);
        let mut st = Stretch::new(Rational::new(3, 2).unwrap(), 5);
        assert!(
            st.pushed >= (HOP + SEARCH) as u64,
            "from_region starts past 0"
        );
        st.pending.l.extend_from_slice(&[0.25, 0.5]);
        st.pending.r.extend_from_slice(&[-0.25, -0.5]);
        st.lend(SourceLayout::Stereo, &mut pool);
        assert!(
            st.pending.l.capacity() >= sizes().pending,
            "a stretcher built from a region borrowed no buffers"
        );
        assert_eq!(
            (&st.pending.l[..], &st.pending.r[..]),
            (&[0.25, 0.5][..], &[-0.25, -0.5][..])
        );
        st.lend(SourceLayout::Stereo, &mut pool);
        assert!(pool.take(SourceLayout::Stereo).is_some(), "one set is left");
        assert!(
            pool.take(SourceLayout::Stereo).is_none(),
            "the second lend took none"
        );
    }
}

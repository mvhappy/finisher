//! One plan item in the mixer (plan 6C Decision 16): read the source (through WSOLA when the
//! speed is not 1), run the effect chain, apply gain × shapes and pan, add into the bus.
//!
//! **Timing (Decision 4).** The item sounds over timeline samples `[sample_at(from),
//! sample_at(to))`. Output sample `n` plays source frame `sample_at(sourceFrom) + (n −
//! sample_at(from))` at speed 1, and at other speeds what [`Wsola`] makes of the source from
//! that same integer anchor (its module doc: "Driving it from the mixer"), so the two paths
//! agree on where the item starts in its source.

use fin_core::eval::AudioItem;
use fin_core::{CoreError, Rational};

use crate::channels::Canonical;
use crate::effects::Chain;
use crate::mix::curves::{Control, Gain, Pan, gain_at, gain_curve, interval, pan_at, pan_curve};
use crate::mix::pan::sides;
use crate::mix::pool::{Pool, Sizes, StretchBufs};
use crate::mix::{PcmSource, SourceLayout};
use crate::stretch::{FRAME, HOP};
use crate::time::range_end;
use crate::{Stereo, Wsola, sample_at};

fn internal(message: &str) -> CoreError {
    CoreError::new("INTERNAL", message.to_string())
}

/// Checks a source's answer (its own layout, exactly `frames` frames) and makes every NaN or
/// ±inf in it silence (readiness audit RENDER-2: one latched the item's IIR effect state, and
/// then the meter, normalisation and the limiter saw a silent mix), answering how many.
fn check_read(buf: &mut Canonical, layout: SourceLayout, frames: usize) -> Result<u64, CoreError> {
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
fn reserve_canonical(buf: &mut Canonical, layout: SourceLayout, frames: usize) {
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
fn read_at(anchor: i64, rel: u64, frames: usize) -> Result<i64, CoreError> {
    let at = range_end(anchor, rel)?;
    range_end(at, frames as u64)?;
    Ok(at)
}

/// The stretch path of an item: its WSOLA, the source frames pushed so far (relative to the
/// anchor) and the output frames made but not yet played.
struct Stretch {
    w: Wsola,
    pushed: u64,
    /// Output frames `[base, base + pending.len())` of the item.
    pending: Stereo,
    base: u64,
    feed: Canonical,
    feed_st: Stereo,
    /// Whether the stretcher has asked the pool for buffers (once, at its first render or
    /// priming step, whatever it already holds).
    lent: bool,
}

impl Stretch {
    fn new(speed: Rational) -> Stretch {
        Stretch {
            w: Wsola::new(speed),
            pushed: 0,
            pending: Stereo::default(),
            base: 0,
            feed: Canonical::Stereo(Stereo::default()),
            feed_st: Stereo::default(),
            lent: false,
        }
    }

    /// The most source frames a render of `block` frames reads when the item was not entered
    /// mid-way: what the block's end needs past what its start needed, which grows by about
    /// HOP × speed per region crossed, plus a frame's slack (the item's first read).
    fn render_bound(&self, block: usize) -> usize {
        let per_region = self.w.input_needed(2 * HOP as u64) - self.w.input_needed(HOP as u64);
        self.w.input_needed(block as u64) as usize
            + (block / HOP + 2) * (per_region as usize + 1)
            + FRAME
    }

    /// The buffers renders of up to `block` frames and priming steps of up to `step` frames
    /// fill at most.
    fn sizes(&self, block: usize, step: usize) -> Sizes {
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

    /// Borrows a set of buffers from `pool` once (see [`ItemMix::lend`]): the pending output
    /// and the WSOLA history move into it, so a stretcher that already holds state (pushed or
    /// pre-rolled frames) borrows too and nothing it plays changes. The read buffers hold
    /// nothing between calls.
    fn lend(&mut self, layout: SourceLayout, pool: &mut Pool) {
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
    fn swap_bufs(&mut self, b: &mut StretchBufs) {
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
    fn push(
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
    fn drop_before(&mut self, keep: u64) {
        let ahead = usize::try_from(keep.saturating_sub(self.base)).unwrap_or(usize::MAX);
        let n = ahead.min(self.pending.len());
        if n > 0 {
            self.pending.l.drain(..n);
            self.pending.r.drain(..n);
            self.base += n as u64;
        }
    }

    /// Item output frames `[rel, rel + n)` into `buf` (in the source's layout, reusing its
    /// allocation), answering the non-finite source samples read (made silence). Calls come in
    /// order; frames before `rel` not yet played are made and dropped (an item is always run
    /// from its first output frame).
    fn take(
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
    fn read_for(&self, rel_end: u64) -> (u64, u64) {
        let need = self.w.input_needed(rel_end);
        (self.pushed, need.saturating_sub(self.pushed))
    }
}

/// An item's mixing state.
pub(crate) struct ItemMix {
    pub asset: String,
    /// The index of the item's source among the mixer's sources (sorted by asset), when it
    /// has one.
    pub source: Option<usize>,
    /// The read cursor of its source the item reads through (`Mixer::prepare`).
    pub cursor: usize,
    /// `None` when the asset has no source (silent; reported by `Mixer::missing`).
    layout: Option<SourceLayout>,
    pub start: i64,
    pub end: i64,
    anchor: i64,
    gain: Gain,
    pan: Pan,
    chain: Chain,
    stretch: Option<Stretch>,
    buf: Canonical,
    /// Non-finite source samples read, made silence.
    pub non_finite: u64,
}

impl ItemMix {
    pub fn new(item: &AudioItem, layout: Option<SourceLayout>) -> Result<ItemMix, CoreError> {
        if !item.speed.is_positive() {
            return Err(internal("an audio item's speed is not positive"));
        }
        let (start, end) = (sample_at(item.from)?, sample_at(item.to)?);
        let unity = item.speed == Rational::from_int(1);
        Ok(ItemMix {
            asset: item.asset.clone(),
            source: None,
            cursor: 0,
            layout,
            start,
            end,
            anchor: sample_at(item.source_from)?,
            gain: gain_curve(&item.gain, start, end)?,
            pan: pan_curve(&item.pan, start, end)?,
            chain: Chain::new(item, layout.unwrap_or(SourceLayout::Stereo))?,
            stretch: (!unity).then(|| Stretch::new(item.speed)),
            buf: Canonical::Stereo(Stereo::default()),
            non_finite: 0,
        })
    }

    /// Frees the item's buffers and its stretcher once it has ended (it is never rendered again:
    /// the mixer skips an item whose end is behind the block). Nothing it played changes.
    pub fn release(&mut self) {
        self.buf = Canonical::Mono(Vec::new());
        self.stretch = None;
    }

    /// The frames the item holds allocated: its read buffer and its stretcher's.
    pub fn buffered(&self) -> usize {
        let buf = match &self.buf {
            Canonical::Mono(m) => m.capacity(),
            Canonical::Stereo(s) => s.l.capacity().max(s.r.capacity()),
        };
        buf + self.stretch.as_ref().map_or(0, |st| {
            // The stretcher's own window and history count as one frame.
            st.pending.l.capacity() + st.feed_st.l.capacity() + 1
        })
    }

    /// The source read the next render of the block `[b0, b1)` makes: `(at, frames)` (`frames`
    /// may be 0 for a stretched item whose pending output covers the block); `None` when the
    /// item does not sound in the block or has no source.
    pub fn read(&self, b0: i64, b1: i64) -> Option<(i64, usize)> {
        self.layout?;
        let (s, e) = (self.start.max(b0), self.end.min(b1));
        if s >= e {
            return None;
        }
        let (rel, n) = ((s - self.start) as u64, (e - s) as u64);
        let (from, k) = match &self.stretch {
            None => (rel, n),
            Some(st) => st.read_for(rel + n),
        };
        let k = usize::try_from(k).ok()?;
        Some((read_at(self.anchor, from, k).ok()?, k))
    }

    /// The source read of the next priming step for the block `[b0, b1)`: a stretched item
    /// entered mid-way whose render would read more than a render of the block reads from an
    /// item's start (its render bound: a few quanta of WSOLA work) reads its catch-up (the
    /// source from its last pushed frame up to what the block's first frame needs) in steps of
    /// at most `step` frames. `None` when it needs no priming.
    pub fn prime_read(&self, b0: i64, b1: i64, step: usize) -> Option<(i64, usize)> {
        self.layout?;
        let st = self.stretch.as_ref()?;
        let (s, e) = (self.start.max(b0), self.end.min(b1));
        if s >= e {
            return None;
        }
        let target = st.w.input_needed((s - self.start) as u64);
        let (_, full) = st.read_for((e - self.start) as u64);
        let bound = st.render_bound((b1 - b0) as usize) as u64;
        if st.pushed >= target || full <= bound {
            return None;
        }
        let k = (target - st.pushed).min(step.max(1) as u64) as usize;
        Some((read_at(self.anchor, st.pushed, k).ok()?, k))
    }

    /// One priming step (see [`ItemMix::prime_read`]): the stretcher consumes the read and
    /// drops its output before the block, which it would have dropped in the render anyway.
    /// The read's non-finite samples are silence and count in [`ItemMix::non_finite`], as the
    /// render's one long read would have counted them (RENDER-2).
    pub fn prime(
        &mut self,
        src: &mut dyn PcmSource,
        b0: i64,
        b1: i64,
        step: usize,
    ) -> Result<(), CoreError> {
        let (Some((_, k)), Some(layout)) = (self.prime_read(b0, b1, step), self.layout) else {
            return Ok(());
        };
        let keep = (self.start.max(b0) - self.start) as u64;
        let (anchor, st) = (
            self.anchor,
            self.stretch.as_mut().expect("primed items stretch"),
        );
        let upto = st.pushed + k as u64;
        self.non_finite += st.push(src, anchor, layout, upto, keep)?;
        Ok(())
    }

    /// Pre-sizes the item's read buffer for renders of up to `block` frames (6F Decision 14);
    /// a stretched item's other buffers come from the mixer's pool ([`ItemMix::lend`]).
    /// Nothing it plays changes.
    pub fn reserve(&mut self, block: usize) {
        if let Some(layout) = self.layout {
            reserve_canonical(&mut self.buf, layout, block);
        }
    }

    /// The layout of a stretched item with a source (the pool it borrows from), else `None`.
    pub fn stretched_layout(&self) -> Option<SourceLayout> {
        self.stretch.as_ref().and(self.layout)
    }

    /// The stretch buffers renders of up to `block` frames and priming steps of up to `step`
    /// frames fill, for a stretched item with a source.
    pub fn sizes(&self, block: usize, step: usize) -> Option<Sizes> {
        self.layout?;
        Some(self.stretch.as_ref()?.sizes(block, step))
    }

    /// A stretched item borrows a set of buffers from `pool` at its first render or priming
    /// step (when one is left). Nothing it plays changes.
    pub fn lend(&mut self, pool: &mut Pool) {
        if let (Some(st), Some(layout)) = (&mut self.stretch, self.layout) {
            st.lend(layout, pool);
        }
    }

    /// [`ItemMix::release`], giving a stretched item's buffers back to `pool`.
    pub fn release_into(&mut self, pool: &mut Pool) {
        if let (Some(st), Some(layout)) = (&mut self.stretch, self.layout) {
            let mut b = StretchBufs::empty(layout);
            st.swap_bufs(&mut b);
            pool.give(layout, b);
        }
        self.release();
    }

    /// The item's effects the chain skipped (unknown kinds).
    pub fn skipped_effects(&self) -> &[crate::effects::SkippedEffect] {
        self.chain.skipped()
    }

    /// Adds the item's part of the block `[b0, b1)` (`b1 − b0 = out.len()`, checked by the
    /// mixer) into `out`.
    pub fn render(
        &mut self,
        src: &mut dyn PcmSource,
        b0: i64,
        b1: i64,
        out: &mut Stereo,
    ) -> Result<(), CoreError> {
        let Some(layout) = self.layout else {
            return Ok(());
        };
        let (s, e) = (self.start.max(b0), self.end.min(b1));
        if s >= e {
            return Ok(());
        }
        let n = (e - s) as usize;
        let rel = (s - self.start) as u64;
        self.non_finite += match &mut self.stretch {
            None => {
                src.read(read_at(self.anchor, rel, n)?, n, &mut self.buf)?;
                check_read(&mut self.buf, layout, n)?
            }
            Some(st) => st.take(src, self.anchor, layout, rel, n, &mut self.buf)?,
        };
        self.chain.process(s, &mut self.buf);
        self.apply(layout, s, e, b0, out);
        Ok(())
    }

    /// Gain × shapes and pan, ramped between control points, added into `out`.
    fn apply(&self, layout: SourceLayout, s: i64, e: i64, b0: i64, out: &mut Stereo) {
        let (xl, xr) = match &self.buf {
            Canonical::Mono(x) => (&x[..], &x[..]),
            Canonical::Stereo(st) => (&st.l[..], &st.r[..]),
        };
        // `powf(10, 0)` is 1: the memo starts as if it had computed 0 dB.
        let mut memo = (0.0f32, 1.0f32);
        let mut n = s;
        while n < e {
            let (g, p) = (self.gain.locate(n), self.pan.locate(n));
            let (c0, c1) = interval(n, &g, &p);
            let a = sides(layout, gain_at(&g, c0, &mut memo), pan_at(&p, c0));
            let b = sides(layout, gain_at(&g, c1, &mut memo), pan_at(&p, c1));
            let ctl = Control {
                c0,
                c1,
                l: [a.0, b.0],
                r: [a.1, b.1],
            };
            let stop = c1.min(e);
            let (i0, o0) = ((n - s) as usize, (n - b0) as usize);
            let k = (stop - n) as usize;
            let (ol, or) = (&mut out.l[o0..o0 + k], &mut out.r[o0..o0 + k]);
            let (xl, xr) = (&xl[i0..i0 + k], &xr[i0..i0 + k]);
            for (j, m) in (n..stop).enumerate() {
                let (gl, gr) = ctl.at(m);
                ol[j] += xl[j] * gl;
                or[j] += xr[j] * gr;
            }
            n = stop;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Review round 2: a stretcher borrows from the pool on its first lend whatever its initial
    /// state (audit-x pre-rolls `Stretch::new` to `pushed = c_j − HOP − SEARCH > 0`), keeping
    /// what it already holds; a second lend borrows nothing more.
    #[test]
    fn lend_borrows_whatever_the_initial_state() {
        let sizes = Sizes {
            feed: 4_096,
            chunk: 4_096,
            pending: 8_192,
            history: 30_000,
        };
        let mut pool = Pool::new([0, 2], [Sizes::default(), sizes]);
        let mut st = Stretch::new(Rational::new(3, 2).unwrap());
        // As if pre-rolled: source frames pushed and output pending before any lend.
        st.pushed = (HOP + crate::stretch::SEARCH) as u64;
        st.pending.l.extend_from_slice(&[0.25, 0.5]);
        st.pending.r.extend_from_slice(&[-0.25, -0.5]);
        st.lend(SourceLayout::Stereo, &mut pool);
        assert!(
            st.pending.l.capacity() >= sizes.pending,
            "a pre-rolled stretcher borrowed no buffers"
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

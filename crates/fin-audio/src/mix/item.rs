//! One plan item in the mixer (plan 6C Decision 16): read the source (through WSOLA when the
//! speed is not 1), run the effect chain, apply gain × shapes and pan, add into the bus.
//!
//! **Timing (Decision 4).** The item sounds over timeline samples `[sample_at(from),
//! sample_at(to))`. Its **origin** is its first sample in the full mix: `sample_at(from)`, or
//! `sample_at(preRoll.origin)` when the range clips it, with the source anchor
//! `sample_at(sourceFrom)`, or `sample_at(preRoll.sourceOrigin)`. Output sample `n` plays source
//! frame `anchor + (n − origin)` at speed 1, and at other speeds what [`Wsola`] makes of the
//! source from that same integer anchor (its module doc: "Driving it from the mixer"), so the
//! two paths agree on where the item starts in its source, and a range plays the frames the
//! full mix plays.
//!
//! **Pre-roll (audit RENDER-3, D6).** When the range clips the item, its effects and stretch
//! start at `sample_at(preRoll.from)` (about 500 ms before the range, on the 512-sample grain
//! grid from the origin; a plan off that grid is refused): the item runs them over the
//! pre-roll and drops what they make, so their state at the range is what the full mix's has
//! converged to (spec §8.2 states the bound). An item with no state to warm (speed 1 and no
//! effect the engine runs) skips its pre-roll and reads nothing before its first sample. The
//! pre-roll is its own step,
//! [`ItemMix::prime`], which a caller may run in pieces before the item sounds (a real-time
//! path priming outside the audible quantum); the item's first render finishes whatever is
//! left. Its reads count from the origin like the item's own ([`Origin`]), and an unstretched
//! item with effects reads the source over the pre-roll too. Its scratch buffer is reserved
//! with the item, not per step (a source read or the stretch's output copy may still replace
//! it).

use fin_core::eval::AudioItem;
use fin_core::{CoreError, Rational};

use crate::channels::Canonical;
use crate::effects::Chain;
use crate::mix::curves::{Control, Gain, Pan, gain_at, gain_curve, interval, pan_at, pan_curve};
use crate::mix::pan::sides;
use crate::mix::{PcmSource, SourceLayout};
use crate::stretch::HOP;
use crate::time::range_end;
use crate::{Stereo, Wsola, sample_at};

/// The pre-roll is run in reads of at most this many frames.
const WARM_CHUNK: usize = 4_096;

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

/// The stretch path of an item: its WSOLA, the end of the source frames pushed so far
/// (relative to the anchor) and the output frames made but not yet played.
struct Stretch {
    w: Wsola,
    pushed: u64,
    /// Output frames `[base, base + pending.len())` of the item.
    pending: Stereo,
    base: u64,
    feed: Canonical,
    feed_st: Stereo,
}

impl Stretch {
    /// A stretch that starts at grain region `region` (output frame `region × HOP` of the item).
    fn new(speed: Rational, region: u64) -> Stretch {
        let w = Wsola::from_region(speed, region);
        Stretch {
            pushed: w.pushed(),
            w,
            pending: Stereo::default(),
            base: region * HOP as u64,
            feed: Canonical::Stereo(Stereo::default()),
            feed_st: Stereo::default(),
        }
    }

    /// Item output frames `[rel, rel + n)` (from the origin) into `buf` (in the source's layout),
    /// answering the non-finite source samples read (made silence). Calls come in order, the
    /// first at the region the stretch starts at; frames before `rel` not yet played are made
    /// and dropped.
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
        let mut bad = 0;
        if need > self.pushed {
            let k = usize::try_from(need - self.pushed)
                .map_err(|_| internal("a stretch read does not fit memory"))?;
            src.read(read_at(anchor, self.pushed, k)?, k, &mut self.feed)?;
            bad = check_read(&mut self.feed, layout, k)?;
            self.feed_st.clear();
            match &self.feed {
                // A mono source is stretched as both channels and read from `l` (Wsola docs).
                Canonical::Mono(m) => {
                    self.feed_st.l.extend_from_slice(m);
                    self.feed_st.r.extend_from_slice(m);
                }
                Canonical::Stereo(s) => {
                    self.feed_st.l.extend_from_slice(&s.l);
                    self.feed_st.r.extend_from_slice(&s.r);
                }
            }
            self.w.process(&self.feed_st, &mut self.pending);
            self.pushed = need;
        }
        assert!(rel >= self.base, "stretch reads come in order");
        let skip = usize::try_from(rel - self.base).expect("pending fits memory");
        assert!(
            self.pending.len() >= skip + n,
            "WSOLA emitted what input_needed promised"
        );
        let (l, r) = (
            &self.pending.l[skip..skip + n],
            &self.pending.r[skip..skip + n],
        );
        match layout {
            SourceLayout::Mono => *buf = Canonical::Mono(l.to_vec()),
            SourceLayout::Stereo => {
                *buf = Canonical::Stereo(Stereo {
                    l: l.to_vec(),
                    r: r.to_vec(),
                })
            }
        }
        self.pending.l.drain(..skip + n);
        self.pending.r.drain(..skip + n);
        self.base = rel + n as u64;
        Ok(bad)
    }
}

/// Where an item starts in the full mix and where its run starts (module docs: Timing,
/// Pre-roll): the one place a plan item's origin, anchor and pre-roll start are read, for every
/// path that mixes it.
pub(crate) struct Origin {
    /// The item's first sample in the full mix, and the source frame it plays.
    pub origin: i64,
    pub anchor: i64,
    /// The grain region the run starts at, and its first sample, `origin + region × HOP`: the
    /// pre-roll start (the item's first sample `start` when it has no pre-roll).
    pub region: u64,
    pub run_from: i64,
}

impl Origin {
    /// `item`'s origin (its `preRoll`'s, else its first sample `start`) and its run's start,
    /// `preRoll.from`. `INTERNAL` unless that lies between the origin and `start` on the grain
    /// grid from the origin (eval_audio's pre-rolls do; a run moved back onto the grid would
    /// start before the effects' first planned segment).
    pub fn of(item: &AudioItem, start: i64) -> Result<Origin, CoreError> {
        let (origin, anchor, warm) = match &item.pre_roll {
            None => (start, sample_at(item.source_from)?, start),
            Some(p) => (
                sample_at(p.origin)?,
                sample_at(p.source_origin)?,
                sample_at(p.from)?,
            ),
        };
        if !(origin <= warm && warm <= start) {
            return Err(internal(
                "an audio item's pre-roll does not lie between its origin and its start",
            ));
        }
        let lead = i128::from(warm) - i128::from(origin);
        if lead % HOP as i128 != 0 {
            return Err(internal(
                "an audio item's pre-roll does not start on the grain grid from its origin",
            ));
        }
        let region = u64::try_from(lead / HOP as i128)
            .map_err(|_| internal("an audio item's pre-roll does not fit"))?;
        let run_from = range_end(origin, region * HOP as u64)?;
        Ok(Origin {
            origin,
            anchor,
            region,
            run_from,
        })
    }
}

/// The pre-roll still to run: from `at` on, with the scratch buffer it is read into.
struct Warm {
    at: i64,
    scratch: Canonical,
}

impl Warm {
    /// A pre-roll from `at`, its scratch reserved for [`WARM_CHUNK`] frames in `layout`.
    fn new(at: i64, layout: SourceLayout) -> Warm {
        let v = || Vec::with_capacity(WARM_CHUNK);
        let scratch = match layout {
            SourceLayout::Mono => Canonical::Mono(v()),
            SourceLayout::Stereo => Canonical::Stereo(Stereo { l: v(), r: v() }),
        };
        Warm { at, scratch }
    }
}

/// An item's mixing state.
pub(crate) struct ItemMix {
    pub asset: String,
    /// `None` when the asset has no source (silent; reported by `Mixer::missing`).
    layout: Option<SourceLayout>,
    pub start: i64,
    pub end: i64,
    /// The item's first sample in the full mix, and the source frame it plays.
    origin: i64,
    anchor: i64,
    /// The pre-roll, until the item's first render has finished it.
    warm: Option<Warm>,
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
        let Origin {
            origin,
            anchor,
            region,
            run_from,
        } = Origin::of(item, start)?;
        let unity = item.speed == Rational::from_int(1);
        let layout_or = layout.unwrap_or(SourceLayout::Stereo);
        let chain = Chain::new(item, layout_or, origin, run_from)?;
        // Nothing to warm: a speed-1 item with no effect the engine runs reads nothing before
        // its first sample (review S3; the rule a read-ahead follows, spec §8.2).
        let warms = run_from < start && !(unity && chain.is_empty());
        Ok(ItemMix {
            asset: item.asset.clone(),
            layout,
            start,
            end,
            origin,
            anchor,
            warm: layout.filter(|_| warms).map(|l| Warm::new(run_from, l)),
            gain: gain_curve(&item.gain, start, end)?,
            pan: pan_curve(&item.pan, start, end)?,
            chain,
            stretch: (!unity).then(|| Stretch::new(item.speed, region)),
            buf: Canonical::Stereo(Stereo::default()),
            non_finite: 0,
        })
    }

    /// Frees the item's buffers and its stretcher once it has ended (it is never rendered again:
    /// the mixer skips an item whose end is behind the block). Nothing it played changes.
    pub fn release(&mut self) {
        self.buf = Canonical::Mono(Vec::new());
        self.stretch = None;
        self.warm = None;
    }

    /// The frames the item holds allocated: its read buffer, its pre-roll's scratch and its
    /// stretcher's.
    pub fn buffered(&self) -> usize {
        let frames = |b: &Canonical| match b {
            Canonical::Mono(m) => m.capacity(),
            Canonical::Stereo(s) => s.l.capacity().max(s.r.capacity()),
        };
        let warm = self.warm.as_ref().map_or(0, |w| frames(&w.scratch));
        frames(&self.buf)
            + warm
            + self.stretch.as_ref().map_or(0, |st| {
                // The stretcher's own window and history count as one frame.
                st.pending.l.capacity() + st.feed_st.l.capacity() + 1
            })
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
        if self.warm.is_some() {
            self.warm_to(src, layout, s, usize::MAX)?;
            self.warm = None;
        }
        let n = (e - s) as usize;
        let mut buf = std::mem::replace(&mut self.buf, Canonical::Mono(Vec::new()));
        let read = self.read(src, layout, s, n, &mut buf);
        self.buf = buf;
        self.non_finite += read?;
        self.chain.process(s, &mut self.buf);
        self.apply(layout, s, e, b0, out);
        Ok(())
    }

    /// The item's own signal (before its effects) over samples `[s, s + n)` into `buf`,
    /// answering the non-finite source samples read.
    fn read(
        &mut self,
        src: &mut dyn PcmSource,
        layout: SourceLayout,
        s: i64,
        n: usize,
        buf: &mut Canonical,
    ) -> Result<u64, CoreError> {
        let rel = u64::try_from(i128::from(s) - i128::from(self.origin))
            .map_err(|_| internal("an item is read before its origin"))?;
        match &mut self.stretch {
            None => {
                src.read(read_at(self.anchor, rel, n)?, n, buf)?;
                check_read(buf, layout, n)
            }
            Some(st) => st.take(src, self.anchor, layout, rel, n, buf),
        }
    }

    /// Runs at most `frames` more frames of the item's pre-roll (module docs), answering whether
    /// it has reached the item's first sample. Steps of any size leave the same state as one
    /// run; the item's first render finishes what is left. Errors as `render`'s.
    pub fn prime(&mut self, src: &mut dyn PcmSource, frames: usize) -> Result<bool, CoreError> {
        match self.layout {
            Some(layout) if self.warm.is_some() => self.warm_to(src, layout, self.start, frames),
            _ => Ok(true),
        }
    }

    /// Runs the source, stretch and effects over the pre-roll from where it stands to `to`, at
    /// most `frames` frames, and drops the output (module docs): only their state is kept.
    /// Non-finite samples read there are made silence but not counted, as they are not played.
    /// Answers whether the pre-roll has reached `to`.
    fn warm_to(
        &mut self,
        src: &mut dyn PcmSource,
        layout: SourceLayout,
        to: i64,
        frames: usize,
    ) -> Result<bool, CoreError> {
        let Some(Warm { at, mut scratch }) = self.warm.take() else {
            return Ok(true);
        };
        let stop = i64::try_from(frames).map_or(to, |f| at.saturating_add(f).min(to));
        let mut pos = at;
        let run = (|| {
            while pos < stop {
                let n = usize::try_from(stop - pos).map_or(WARM_CHUNK, |k| k.min(WARM_CHUNK));
                self.read(src, layout, pos, n, &mut scratch)?;
                self.chain.process(pos, &mut scratch);
                pos += n as i64;
            }
            Ok::<(), CoreError>(())
        })();
        self.warm = Some(Warm { at: pos, scratch });
        run.map(|()| pos >= to)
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

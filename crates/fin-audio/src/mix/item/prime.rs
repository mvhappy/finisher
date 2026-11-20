//! Priming (6F Decision 14, with Batch X's pre-roll, audit RENDER-3, D6): the work an item does
//! before the first block it sounds in, which a real-time caller runs in steps outside its
//! audible quantum, each step's read announced as a want first. Two kinds, one path:
//!
//! - **The pre-roll** of an item a range or a seek clips: its source, stretch and effects from
//!   `preRoll.from` to its first sample, the output dropped (what [`ItemMix::warm`] and a
//!   render run, in steps of output frames).
//! - **The catch-up** of a stretched item entered mid-way without one (a mixer started inside
//!   it): its WSOLA from its run's start to the block, the output dropped.
//!
//! Each step spends at most a budget of frames over every item. Both kinds push the
//! stretcher's input through the one `Stretch::push` in reads of at most the budget's source
//! frames (a catch-up and an effect-less stretched pre-roll drop the output as it comes); a
//! pre-roll with effects then runs what the stretcher made through them, at most the budget's
//! frames at a time, in the loop `warm` and a render run (`ItemMix::warm_run`); an
//! unstretched pre-roll reads its source in that loop. The steps are bit-identical to the one
//! run a render makes (WSOLA's output does not depend on how its input is chunked, nor an
//! effect's on its block lengths), and they run through the item's read buffer and the
//! stretch buffers the pool lends, so a prepared mixer's steps allocate nothing.

use fin_core::CoreError;

use super::ItemMix;
use crate::channels::Canonical;
use crate::mix::PcmSource;
use crate::mix::item_stretch::read_at;

/// What a step does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Act {
    /// Pushes `k` more source frames through the stretcher, dropping its output before item
    /// frame `keep`; `warm`: a pre-roll's push (its non-finite samples are not played, so not
    /// counted), else a catch-up's (counted, as the render's one long read would).
    Push { k: usize, keep: u64, warm: bool },
    /// Runs the pre-roll's next `n` frames: the source read (unstretched) or the output the
    /// stretcher holds, through the effects.
    Warm { n: usize },
}

/// One priming step of one item ([`ItemMix::prime_step`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PrimeStep {
    /// The source read it makes: its first frame and length (0 frames: none, the step runs
    /// output the stretcher already made through the effects).
    pub at: i64,
    pub frames: usize,
    /// Its share of the budget: the source frames it pushes or reads, or the frames its
    /// effects run.
    pub cost: usize,
    act: Act,
}

impl ItemMix {
    /// The item's next priming step for the block `[b0, b1)` within `budget` frames (module
    /// docs), or `None` when it needs none: its pre-roll while that is short of the item's
    /// first sample in the block (once the pre-roll has begun by the block's end), else, for a
    /// stretched item entered mid-way whose render would read more than its render bound (a
    /// few quanta of WSOLA work), its catch-up up to what the block's first frame needs.
    pub fn prime_step(&self, b0: i64, b1: i64, budget: usize) -> Option<PrimeStep> {
        self.layout?;
        if budget == 0 || self.end <= b0 {
            return None;
        }
        let s = self.start.max(b0);
        if let Some(run) = self.pre_roll.as_ref().filter(|r| r.at < s) {
            return (run.at < b1).then(|| self.warm_step(run.at, s, budget))?;
        }
        if self.start >= b1 {
            return None;
        }
        let st = self.stretch.as_ref()?;
        let target = st.w.input_needed(self.rel(s));
        let (_, full) = st.read_for(self.rel(self.end.min(b1)));
        let bound = st.render_bound((b1 - b0) as usize) as u64;
        if st.pushed >= target || full <= bound {
            return None;
        }
        let k = (target - st.pushed).min(budget as u64) as usize;
        Some(PrimeStep {
            at: read_at(self.anchor, st.pushed, k).ok()?,
            frames: k,
            cost: k,
            act: Act::Push {
                k,
                keep: self.rel(s),
                warm: false,
            },
        })
    }

    /// The pre-roll's next step from `at` towards `s`.
    fn warm_step(&self, at: i64, s: i64, budget: usize) -> Option<PrimeStep> {
        let left = usize::try_from(s - at).unwrap_or(usize::MAX);
        let (at_rel, s_rel) = (self.rel(at), self.rel(s));
        let Some(st) = &self.stretch else {
            let n = left.min(budget);
            return Some(PrimeStep {
                at: read_at(self.anchor, at_rel, n).ok()?,
                frames: n,
                cost: n,
                act: Act::Warm { n },
            });
        };
        let ready = st.made().min(s_rel).saturating_sub(at_rel);
        if ready > 0 && !self.chain.is_empty() {
            let n = usize::try_from(ready).map_or(budget, |r| r.min(budget));
            return Some(PrimeStep {
                at: read_at(self.anchor, st.pushed, 0).ok()?,
                frames: 0,
                cost: n,
                act: Act::Warm { n },
            });
        }
        // More input; with no effect to run the output through, it is dropped as it comes.
        let keep = if self.chain.is_empty() { s_rel } else { at_rel };
        let k = st.w.input_needed(s_rel).saturating_sub(st.pushed);
        let k = usize::try_from(k).map_or(budget, |k| k.min(budget));
        Some(PrimeStep {
            at: read_at(self.anchor, st.pushed, k).ok()?,
            frames: k,
            cost: k,
            act: Act::Push {
                k,
                keep,
                warm: true,
            },
        })
    }

    /// Runs the step [`ItemMix::prime_step`] answers for the same arguments (the source must
    /// hold its read), answering its cost (0: none). The output is dropped and the position is
    /// the mixer's; on an error, drop the mixer (as for a render).
    pub fn prime(
        &mut self,
        src: &mut dyn PcmSource,
        b0: i64,
        b1: i64,
        budget: usize,
    ) -> Result<usize, CoreError> {
        let (Some(step), Some(layout)) = (self.prime_step(b0, b1, budget), self.layout) else {
            return Ok(0);
        };
        match step.act {
            Act::Push { k, keep, warm } => {
                let anchor = self.anchor;
                let st = self
                    .stretch
                    .as_mut()
                    .expect("a push primes a stretched item");
                let bad = st.push(src, anchor, layout, st.pushed + k as u64, keep)?;
                st.drop_before(keep);
                if !warm {
                    self.non_finite += bad;
                } else if let Some(run) = &mut self.pre_roll {
                    // The pre-roll stands where the stretcher's kept output starts (unmoved
                    // when effects still have to run it).
                    let kept = i64::try_from(st.base.min(keep)).unwrap_or(i64::MAX);
                    run.at = run.at.max(self.origin.saturating_add(kept));
                }
            }
            Act::Warm { n } => {
                let mut run = self.pre_roll.take().expect("a warm step has a pre-roll");
                let mut buf = std::mem::replace(&mut self.buf, Canonical::Mono(Vec::new()));
                let stop = run.at.saturating_add(n as i64);
                let r = self.warm_run(src, layout, &mut run.at, stop, n, &mut buf);
                self.buf = buf;
                self.pre_roll = Some(run);
                r?;
            }
        }
        Ok(step.cost)
    }
}

//! The per-item effect chain (spec §8.4; plan 6C Decisions 13, 15 and 16): the item's enabled
//! effects in plan order, run on its own signal after WSOLA and before gain and pan.
//!
//! **Contract the mixer relies on.** [`Chain::process`] is called with the item's own signal
//! (1 channel for a mono source, 2 for stereo: effects run before pan) for consecutive,
//! non-overlapping timeline sample ranges in order, starting at the sample the chain was made
//! for (`run_from`: the item's first sample, or its pre-roll's start). Its output depends only
//! on the samples and their timeline positions, never on how the range is cut into calls
//! (Decision 17): coefficient updates sit on a grid of [`BLOCK`] samples anchored at the item's
//! **origin** (its first sample in the full mix, `preRoll.origin` when the range clips it, else
//! `sample_at(item.from)`), the detectors' windows are in the phase of frames since that origin,
//! and filter and detector state carries across calls. State is created by [`Chain::new`], at
//! rest at `run_from` (audit RENDER-3: a range that clips the item warms the chain from about
//! 500 ms before it, spec §8.2).
//!
//! **Blocks.** The chain cuts every call at the grid edges. At the start of each grid block
//! (or the first time a block is entered mid-way, when a render starts inside an item) every
//! effect's [`Effect::update`] reads its parameters at the **block's first sample** and
//! recomputes its coefficients; then each effect in plan order runs [`Effect::run`] over the
//! part of the block in hand. So within a block coefficients never move, and an effect sees the
//! previous effect's output for the same samples.
//!
//! **Flush to zero (readiness audit RENDER-7).** Right before each block's update every effect's
//! [`Effect::flush`] zeroes the filter and smoother states below [`FLUSH_BELOW`]: after the audio
//! stops they would decay through the `f32` subnormals (a CPU cliff on x86). On the grid, so the
//! output still does not depend on how a render is cut into calls.
//!
//! **Adding an effect.** Implement [`Effect`] (build its [`params::ParamCurve`]s from
//! [`params::ParamsAt`] in the constructor, design in `f64` with `libm` in `update`, run scalar
//! `f32` in `run`, state per channel or linked across `ch`), then add its kind to
//! [`Chain::new`]'s match. A kind the engine does not know (a newer model's) is skipped and
//! listed by [`Chain::skipped`] (and [`crate::Mixer::skipped_effects`]).

pub mod biquad;
pub mod compressor;
pub mod deesser;
pub mod detector;
pub mod eq;
pub mod gate;
pub mod params;

use fin_core::CoreError;
use fin_core::eval::AudioItem;

use crate::channels::Canonical;
use crate::mix::SourceLayout;
use crate::sample_at;

/// Samples between coefficient updates (spec §8.4).
pub const BLOCK: i64 = 64;

/// States smaller than this in magnitude are flushed to zero at each block (RENDER-7): far
/// below anything audible, and far above the `f32` subnormals (below 1.18e-38).
pub const FLUSH_BELOW: f32 = 1e-30;

/// `v`, or `+0.0` when `|v| <` [`FLUSH_BELOW`].
#[inline]
pub(crate) fn flush(v: f32) -> f32 {
    if v.abs() < FLUSH_BELOW { 0.0 } else { v }
}

/// One effect's running state.
pub trait Effect {
    /// Reads the parameters at grid sample `n` (a block's first sample) and recomputes the
    /// coefficients the next [`Effect::run`] calls use.
    fn update(&mut self, n: i64);
    /// Zeroes every state below [`FLUSH_BELOW`]; called at each grid block's start, before
    /// [`Effect::update`].
    fn flush(&mut self);
    /// Processes frames in place: `ch` holds 1 (mono) or 2 (L, R) slices of equal length, all
    /// inside one grid block, following the previous call's frames.
    fn run(&mut self, ch: &mut [&mut [f32]]);
}

/// An effect the plan names but this engine does not know: skipped (it does not sound).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedEffect {
    /// The plan item (`AudioItem::item`).
    pub item: String,
    /// The effect's id.
    pub effect: String,
    pub kind: String,
}

/// An item's enabled effects in plan order.
pub struct Chain {
    /// The grid's anchor: the item's origin.
    start: i64,
    /// The grid block whose parameters are loaded (its first sample).
    loaded: Option<i64>,
    fx: Vec<Box<dyn Effect>>,
    skipped: Vec<SkippedEffect>,
}

impl Chain {
    /// The chain for `item`'s effects on a source of `layout`, its grid anchored at sample
    /// `origin` and its state at rest at sample `run_from` (`origin ≤ run_from`). Errors:
    /// `TIME_OVERFLOW` when a time does not fit a sample index.
    pub fn new(
        item: &AudioItem,
        layout: SourceLayout,
        origin: i64,
        run_from: i64,
    ) -> Result<Chain, CoreError> {
        let _ = layout; // the effects so far run whatever channels they are handed
        let (start, end) = (run_from, sample_at(item.to)?);
        let phase = u64::try_from(i128::from(run_from) - i128::from(origin))
            .map_err(|_| CoreError::new("INTERNAL", "an effect chain starts before its origin"))?;
        let mut fx: Vec<Box<dyn Effect>> = Vec::new();
        let mut skipped = Vec::new();
        for e in &item.effects {
            match e.kind.as_str() {
                "eq" => fx.push(Box::new(eq::Eq::new(e, start, end)?)),
                "compressor" => {
                    fx.push(Box::new(compressor::Compressor::new(e, start, end, phase)?))
                }
                "gate" => fx.push(Box::new(gate::Gate::new(e, start, end, phase)?)),
                "deEsser" => fx.push(Box::new(deesser::DeEsser::new(e, start, end, phase)?)),
                _ => skipped.push(SkippedEffect {
                    item: item.item.clone(),
                    effect: e.id.clone(),
                    kind: e.kind.clone(),
                }),
            }
        }
        Ok(Chain {
            start: origin,
            loaded: None,
            fx,
            skipped,
        })
    }

    /// Whether the chain runs no effect (none planned, or only kinds this engine skips): it
    /// then holds no state, and a pre-roll has nothing to warm in it.
    pub fn is_empty(&self) -> bool {
        self.fx.is_empty()
    }

    /// The effects the plan names that this engine skipped, in plan order.
    pub fn skipped(&self) -> &[SkippedEffect] {
        &self.skipped
    }

    /// Processes `buf` in place; its first frame is timeline sample `at`.
    pub fn process(&mut self, at: i64, buf: &mut Canonical) {
        if self.fx.is_empty() {
            return;
        }
        let len = match buf {
            Canonical::Mono(m) => m.len(),
            Canonical::Stereo(s) => s.l.len(),
        };
        let mut i = 0usize;
        while i < len {
            let n = at + i as i64;
            // In i128: an item may span more than i64 samples apart (Task 7's overflow rules).
            let into =
                (i128::from(n) - i128::from(self.start)).rem_euclid(i128::from(BLOCK)) as i64;
            let block = n - into;
            if self.loaded != Some(block) {
                for f in &mut self.fx {
                    f.flush();
                    f.update(block);
                }
                self.loaded = Some(block);
            }
            let stop = len.min(i + (BLOCK - into) as usize);
            match buf {
                Canonical::Mono(m) => {
                    let mut ch = [&mut m[i..stop]];
                    self.fx.iter_mut().for_each(|f| f.run(&mut ch));
                }
                Canonical::Stereo(s) => {
                    let mut ch = [&mut s.l[i..stop], &mut s.r[i..stop]];
                    self.fx.iter_mut().for_each(|f| f.run(&mut ch));
                }
            }
            i = stop;
        }
    }
}

//! The mixer (spec §8.2, §9.1 item 3; plan 6C Decisions 3, 4, 16 and 17).
//!
//! The `fin-core` [`AudioPlan`] is the only input: the mixer never reads the model. Each item,
//! in plan order, reads its source (through [`crate::Wsola`] when its speed is not 1), runs its
//! effect chain ([`crate::effects::Chain`]), takes gain × shapes and pan, and is added into the
//! master bus, so the bus is `((0 + item₀) + item₁) + …` sample by sample.
//!
//! - **Time** is sample-exact: every item, gain, shape and pan edge is `sample_at` of its own
//!   rational (`round_half_up(t × 48000)`), never a sum of lengths ([`curves`]).
//! - **Gain, shapes and pan** are evaluated at control points (every 32 samples on the
//!   timeline grid and at every segment edge) and ramped linearly in amplitude between them;
//!   gain is `10^(dB/20)` (`libm::powf`), `equalPower` is `sqrt(x)`, beziers ease through
//!   `fin_core::eval::bezier_y`.
//! - **Decision (Task 7 review): the control grid is the timeline's.** The every-32-samples
//!   control points are the multiples of 32 of the *absolute timeline sample index*, not of
//!   the item's own first sample. Every item and every crossfade partner therefore
//!   shares one grid, and a control interval is a function of the sample index alone. The
//!   cost: an item moved by a number of samples that is not a multiple of 32 ramps between
//!   slightly different points, so it is not bit-identical to the original shifted (pinned by
//!   the `control_grid_is_on_the_timeline` test).
//! - **Overflow:** a block's end, an item's source reads and their exclusive ends must fit an
//!   `i64`; otherwise `render` answers `TIME_OVERFLOW` instead of wrapping.
//! - **Pan** is constant power for a mono source (which is also its one −3 dB upmix) and
//!   balance for stereo ([`pan`]); effects therefore run on one channel for mono.
//! - **Streaming:** [`Mixer::render`] fills blocks of any length from the plan's `from` on, and
//!   the output does not depend on the block lengths: control intervals are a function of the
//!   sample index, the stretcher and the effects carry their state across blocks, and each
//!   item's state starts at its first sample, or at its pre-roll's.
//! - **Ranges (audit RENDER-3, D6):** the output does not depend on where the plan's range
//!   starts either, within the bound spec §8.2 states. An item the range clips carries a
//!   `preRoll`: its source anchor, WSOLA's grain grid, its effect blocks and its detectors'
//!   windows are anchored at its origin (its first sample in the full mix), and its effects and
//!   stretch run from about 500 ms before the range, their output dropped ([`item`]; in steps
//!   before the first block with [`Mixer::warm`], else at the item's first block). The
//!   range is then the full mix bit for bit when the pre-roll reaches the origin; past that,
//!   effects match up to their state's convergence, WSOLA once the two runs' grain offsets meet.
//! - **Memory:** an item frees its buffers once it has ended, and a source is dropped (closed)
//!   once every item reading it has ended, so a long plan holds only what is still to play.
//! - **Driven by its wants (6F Decision 14).** The preview's worklet holds no source PCM, only
//!   short windows of it: [`Mixer::prepare`] gives every item a read cursor of its source and
//!   pre-sizes the item buffers (a stretched item's from a pool sized by how many can sound at
//!   once, not by how many are still to come), [`Mixer::wants_into`] answers the exact source
//!   reads the next block makes (one per cursor), and the block's renders then allocate
//!   nothing. Before an item sounds, [`Mixer::prime`] runs what its first render would
//!   otherwise run in one go, in budgeted steps whose reads are wants too: its pre-roll (the
//!   one loop [`Mixer::warm`] and a render run) and, for a stretched item entered mid-way (a
//!   mixer started inside it without one), its WSOLA's catch-up from its run's start, both
//!   bit-identical to the render's one run. What `render` plays is unchanged.
//! - A source missing from the map is silent and listed by [`Mixer::missing`]; an effect of a
//!   kind the engine does not know is skipped and listed by [`Mixer::skipped_effects`].
//! - **Non-finite samples** a source answers (NaN, ±inf) are silence from the read on, before
//!   any effect sees them, and counted by [`Mixer::non_finite`] (readiness audit RENDER-2).

pub(crate) mod curves;
mod item;
mod item_stretch;
mod pan;
mod pool;

pub use item::{WARM_CHUNK, WARM_INPUT, warm_input_max};

use std::collections::{BTreeMap, BTreeSet};

use fin_core::CoreError;
use fin_core::eval::AudioPlan;

use crate::channels::Canonical;
use crate::effects::SkippedEffect;
use crate::time::range_end;
use crate::{Stereo, sample_at};
use item::ItemMix;
use pool::{Pool, Sizes, side_index};

/// A source's canonical layout (Decision 3): it picks the pan law.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceLayout {
    Mono,
    Stereo,
}

/// One asset's 48 kHz canonical PCM, readable at any frame.
pub trait PcmSource {
    /// The layout every `read` answers in.
    fn layout(&self) -> SourceLayout;
    /// Replaces `out` with source frames `[at, at + frames)` in [`PcmSource::layout`]'s
    /// layout, exactly `frames` long; frames outside the source (before 0 or past its end) are
    /// zeros.
    fn read(&mut self, at: i64, frames: usize, out: &mut Canonical) -> Result<(), CoreError>;
}

/// One read cursor's source read for the next block (6F Decision 14): `frames` source frames
/// from `at` of the source at index `source` (the sorted position of its asset among the
/// sources given to [`Mixer::new`]), read by plan item `item` through cursor `cursor` (see
/// [`Mixer::prepare`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Want {
    pub source: usize,
    pub cursor: usize,
    pub item: usize,
    pub at: i64,
    pub frames: usize,
}

/// Renders an [`AudioPlan`] block by block from its `from`.
pub struct Mixer {
    items: Vec<ItemMix>,
    sources: BTreeMap<String, Box<dyn PcmSource>>,
    missing: Vec<String>,
    skipped: Vec<SkippedEffect>,
    position: i64,
    /// The last end of the items reading each source: past it the source is closed.
    last_end: BTreeMap<String, i64>,
    /// The read cursors each source needs (by source index, [`Mixer::prepare`]).
    cursors: Vec<usize>,
    /// The stretch buffers not lent out ([`Mixer::prepare`]; empty otherwise).
    pool: Pool,
}

/// Gives each item still to sound after `position` that `group` puts in a group the lowest
/// lane of its group that no item it may share a block of `block` frames with holds: two items
/// `[s₁, e₁)` and `[s₂, e₂)` with `e₁ ≤ s₂` are both active in some block exactly when
/// `s₂ − e₁ < block − 1`. Greedy in start order (then plan order), which uses the fewest
/// lanes. Answers `(item, lane)` pairs and the lane count per group.
fn lanes(
    items: &[ItemMix],
    position: i64,
    block: usize,
    group: impl Fn(&ItemMix) -> Option<usize>,
) -> (Vec<(usize, usize)>, Vec<usize>) {
    let gap = i64::try_from(block.max(1) - 1).unwrap_or(i64::MAX);
    let mut order: Vec<(usize, usize)> = (0..items.len())
        .filter(|&i| items[i].end > position)
        .filter_map(|i| Some((i, group(&items[i])?)))
        .collect();
    order.sort_by_key(|&(i, _)| (items[i].begins(), i));
    // Per group, each lane's last end.
    let mut ends: Vec<Vec<i64>> = Vec::new();
    let mut got = Vec::with_capacity(order.len());
    for (i, g) in order {
        let (start, end) = (items[i].begins(), items[i].end);
        if ends.len() <= g {
            ends.resize(g + 1, Vec::new());
        }
        let lanes = &mut ends[g];
        let free = lanes.iter().position(|&e| e.saturating_add(gap) <= start);
        let c = free.unwrap_or_else(|| {
            lanes.push(i64::MIN);
            lanes.len() - 1
        });
        lanes[c] = lanes[c].max(end);
        got.push((i, c));
    }
    (got, ends.iter().map(Vec::len).collect())
}

/// Gives each item still to sound after `position` a read cursor of its source ([`lanes`]
/// by source); answers the cursor count per source.
fn assign_cursors(items: &mut [ItemMix], position: i64, block: usize) -> Vec<usize> {
    let (got, counts) = lanes(items, position, block, |i| i.source);
    for (i, c) in got {
        items[i].cursor = c;
    }
    counts
}

impl Mixer {
    /// A mixer for `plan` over `sources` (keyed by asset id). Errors: `TIME_OVERFLOW` when a
    /// time does not fit a sample index, `INTERNAL` for a non-positive speed (which
    /// `eval_audio` never plans).
    pub fn new(
        plan: &AudioPlan,
        sources: BTreeMap<String, Box<dyn PcmSource>>,
    ) -> Result<Mixer, CoreError> {
        let mut missing = BTreeSet::new();
        let mut items = Vec::with_capacity(plan.items.len());
        let mut skipped = Vec::new();
        let mut last_end = BTreeMap::new();
        let index: BTreeMap<&str, usize> = sources
            .keys()
            .enumerate()
            .map(|(i, a)| (a.as_str(), i))
            .collect();
        for it in &plan.items {
            let layout = sources.get(&it.asset).map(|s| s.layout());
            if layout.is_none() {
                missing.insert(it.asset.clone());
            }
            let mut item = ItemMix::new(it, layout)?;
            item.source = index.get(it.asset.as_str()).copied();
            let end = last_end.entry(it.asset.clone()).or_insert(item.end);
            *end = (*end).max(item.end);
            skipped.extend_from_slice(item.skipped_effects());
            items.push(item);
        }
        let position = sample_at(plan.from)?;
        let cursors = assign_cursors(&mut items, position, 1);
        Ok(Mixer {
            items,
            sources,
            missing: missing.into_iter().collect(),
            skipped,
            position,
            last_end,
            cursors,
            pool: Pool::default(),
        })
    }

    /// Fills `out` (its length is the block length; `r` is resized to match `l`) with the next
    /// frames of the mix and advances [`Mixer::position`] by that length. `TIME_OVERFLOW` (and
    /// no change) when the block's end, or a source read's, would pass `i64::MAX`. A source's
    /// read error is returned as is; the mixer's item state is then partly advanced, so drop it (a new one
    /// starts again from the plan's `from`).
    pub fn render(&mut self, out: &mut Stereo) -> Result<(), CoreError> {
        let n = out.l.len();
        out.l.fill(0.0);
        out.r.clear();
        out.r.resize(n, 0.0);
        let b0 = self.position;
        let b1 = range_end(b0, n as u64)?;
        for item in &mut self.items {
            if item.end <= b0 || item.start >= b1 {
                continue;
            }
            if let Some(src) = self.sources.get_mut(&item.asset) {
                item.lend(&mut self.pool);
                item.render(src.as_mut(), b0, b1, out)?;
            }
            if item.end <= b1 {
                item.release_into(&mut self.pool);
            }
        }
        // A source no item reads after this block is closed (6C Task 21 review S2).
        self.sources
            .retain(|asset, _| self.last_end.get(asset).is_some_and(|&e| e > b1));
        self.position = b1;
        Ok(())
    }

    /// Prepares the mixer to be driven through [`Mixer::wants_into`] in blocks of at most
    /// `block` frames (6F Decision 14): assigns each item a read cursor of its source, so that
    /// no two items one block can reach share one, pre-sizes every item's read buffer, and
    /// fills the stretch buffer pool with one set per stretched item of a layout that one block
    /// can reach at once (the same rule across every source), each sized for the largest of
    /// them, so that renders of up to `block` frames and [`Mixer::prime`] steps of up to
    /// `step` frames never allocate. A stretched item still to come reserves only its read
    /// buffer. Nothing it plays changes.
    pub fn prepare(&mut self, block: usize, step: usize) {
        self.cursors = assign_cursors(&mut self.items, self.position, block);
        let mut sizes = [Sizes::default(); 2];
        for item in self.items.iter_mut().filter(|i| i.end > self.position) {
            item.reserve(block, step);
            if let (Some(layout), Some(s)) = (item.stretched_layout(), item.sizes(block, step)) {
                let side = &mut sizes[side_index(layout)];
                *side = side.max(s);
            }
        }
        let (_, counts) = lanes(&self.items, self.position, block, |i| {
            i.stretched_layout().map(side_index)
        });
        let count = |g: usize| counts.get(g).copied().unwrap_or(0);
        self.pool = Pool::new([count(0), count(1)], sizes);
    }

    /// The read cursors source `source` (its index among the sources by asset) needs: the
    /// most items reading it that one block can reach at once.
    pub fn cursors(&self, source: usize) -> usize {
        self.cursors.get(source).copied().unwrap_or(0)
    }

    /// The source reads the next [`Mixer::render`] of `frames` frames makes, one per active
    /// read cursor (an item, or a stretched item's input), in plan order, into `out`: answers
    /// how many there are and writes the first `out.len()` (nothing is allocated). Every read
    /// of that render is exactly one of them (`wants_cover_every_read`); a stretched item's
    /// want may be empty (its pending output covers the block).
    pub fn wants_into(&self, frames: usize, out: &mut [Want]) -> usize {
        self.collect(frames, out, |item, b0, b1| item.read_want(b0, b1))
    }

    /// The source reads the next [`Mixer::prime`] makes (as [`Mixer::wants_into`], a step
    /// that runs output the stretcher already made through the effects wanting 0 frames):
    /// each item's priming step ([`item`]'s `prime` module): its pre-roll (Batch X, D6: the
    /// stretch and effects from `preRoll.from` to its first sample) or, for a stretched item
    /// entered mid-way whose render of `frames` frames would read more than a render from its
    /// start does (a few quanta of WSOLA work), its catch-up, `step` frames in all (in plan
    /// order: the first such items take it). 0 when the next render needs no priming.
    pub fn prime_wants_into(&self, frames: usize, step: usize, out: &mut [Want]) -> usize {
        let mut left = step.max(1);
        self.collect(frames, out, |item, b0, b1| {
            let p = item.prime_step(b0, b1, left)?;
            left -= p.cost;
            Some((p.at, p.frames))
        })
    }

    /// One priming step for the next render of `frames` frames: each item that
    /// [`Mixer::prime_wants_into`] lists runs the step it lists (`step` frames in all), its
    /// output dropped. The position does not move, and the render after the last step is
    /// bit-identical to one without priming (which warms and catches up in the render), as
    /// to one after [`Mixer::warm`]. Answers whether another step is needed. On an error,
    /// drop the mixer (as for [`Mixer::render`]).
    pub fn prime(&mut self, frames: usize, step: usize) -> Result<bool, CoreError> {
        let b0 = self.position;
        let b1 = range_end(b0, frames as u64)?;
        let mut left = step.max(1);
        for item in &mut self.items {
            if left == 0 {
                break;
            }
            if item.end <= b0 || item.begins() >= b1 {
                continue;
            }
            let Some(src) = self.sources.get_mut(&item.asset) else {
                continue;
            };
            if item.prime_step(b0, b1, left).is_none() {
                continue;
            }
            item.lend(&mut self.pool);
            left -= item.prime(src.as_mut(), b0, b1, left)?;
        }
        Ok(self.prime_wants_into(frames, step, &mut []) > 0)
    }

    fn collect(
        &self,
        frames: usize,
        out: &mut [Want],
        mut read: impl FnMut(&ItemMix, i64, i64) -> Option<(i64, usize)>,
    ) -> usize {
        let b0 = self.position;
        let Ok(b1) = range_end(b0, frames as u64) else {
            return 0;
        };
        let mut n = 0;
        for (i, item) in self.items.iter().enumerate() {
            if item.end <= b0 || item.begins() >= b1 {
                continue;
            }
            let (Some(source), Some((at, frames))) = (item.source, read(item, b0, b1)) else {
                continue;
            };
            if let Some(w) = out.get_mut(n) {
                *w = Want {
                    source,
                    cursor: item.cursor,
                    item: i,
                    at,
                    frames,
                };
            }
            n += 1;
        }
        n
    }

    /// Runs at most `frames` more output frames of each item's pre-roll, in reads of at most
    /// `frames` (and [`warm_input_max`] source frames; `render` runs what is left at the item's
    /// first block), answering whether every pre-roll is done. [`Mixer::prime`] runs the same
    /// pre-roll in steps of a budget of frames over every item, its reads announced as wants
    /// and its buffers lent (a prepared mixer's real-time path); the two mix freely, and
    /// stretch buffers this allocates before [`Mixer::prepare`] move into the pool's at the
    /// item's first priming step or render. Warming in steps of any size
    /// before rendering changes nothing in the output; it only moves the work out of the blocks
    /// (a real-time caller warms outside its audible quantum). Errors as `render`'s.
    pub fn warm(&mut self, frames: usize) -> Result<bool, CoreError> {
        let mut done = true;
        for item in &mut self.items {
            if let Some(src) = self.sources.get_mut(&item.asset) {
                done &= item.warm(src.as_mut(), frames)?;
            }
        }
        Ok(done)
    }

    /// The frames the items hold allocated (their read and stretch buffers): an item that has
    /// ended holds none (6C Task 21 review S2).
    pub fn buffered_frames(&self) -> usize {
        self.items.iter().map(ItemMix::buffered).sum()
    }

    /// The sources still open: a source is closed once every item reading it has ended.
    pub fn open_sources(&self) -> usize {
        self.sources.len()
    }

    /// The timeline sample the next `render` starts at.
    pub fn position(&self) -> i64 {
        self.position
    }

    /// The effects of kinds this engine does not know (a newer model's), in plan order:
    /// skipped, so their items play without them.
    pub fn skipped_effects(&self) -> &[SkippedEffect] {
        &self.skipped
    }

    /// The NaN and ±inf samples each source answered so far, by asset (sorted; only those
    /// with any): the mixer read them as silence (readiness audit RENDER-2).
    pub fn non_finite(&self) -> Vec<(String, u64)> {
        let mut by: BTreeMap<&str, u64> = BTreeMap::new();
        for it in self.items.iter().filter(|it| it.non_finite > 0) {
            *by.entry(&it.asset).or_default() += it.non_finite;
        }
        by.into_iter().map(|(a, n)| (a.to_string(), n)).collect()
    }

    /// The NaN and ±inf samples every source answered so far, in all ([`Mixer::non_finite`]
    /// summed, allocating nothing).
    pub fn non_finite_total(&self) -> u64 {
        self.items.iter().map(|it| it.non_finite).sum()
    }

    /// The assets the plan names but no source was given for (sorted, once each); their items
    /// are silent.
    pub fn missing(&self) -> &[String] {
        &self.missing
    }
}

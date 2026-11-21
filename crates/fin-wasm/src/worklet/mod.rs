//! The worklet build (6F Decisions 2 and 14): the `fin-audio` mixer for the
//! `AudioWorkletGlobalScope`, behind `extern "C"` functions over a bump arena, importing nothing
//! (no `TextDecoder`, no `fetch`; the transcendentals are `libm`'s pure Rust, as on every A0
//! target).
//!
//! **One quantum.** Before each 128-frame quantum JS asks what the mixer will read
//! (`fin_mix_wants`: one want `{source, cursor, at, frames}` per active read cursor, at most
//! `fin_mix_wants_max` of them), copies exactly those frames from the asset's ring into the
//! cursor's span slot (`fin_mix_window` returns where), then calls `fin_mix_render`. The wants
//! answer for a whole quantum, and a shorter render reads a part of them (and primes exactly
//! when they were priming wants). [`Worklet`] is the same surface as plain Rust,
//! which the native tests drive; the `extern "C"` functions (`abi`, wasm32 only) wrap one
//! instance of it.
//!
//! **Seek and priming.** A seek (and a plan or source change, which rebuilds the mixer at the
//! position) sounds the plan from there as a range from there would (Batch X, D6;
//! [`sounded_from`]): each item it clips carries the pre-roll [`fin_core::eval::PreRoll::at_seek`]
//! gives, about 500 ms of source, stretch and effects run before its first sample and dropped,
//! so preview after a seek is the export of that range (within D6's bound). The mixer primes
//! that pre-roll before the first quantum it sounds in (`Mixer::prime`, the one path that also
//! catches up a stretched item a plan enters mid-way): the wants are its reads (at most
//! [`PRIME_STEP`] frames per render over every item, within the quantum budget) and a render
//! runs it without playing: it writes silence, answers [`Rendered::Priming`] (`1`), sets
//! [`Stats::last_primed`] and the position stays (the scheduler holds video, as for an
//! underrun). The result is bit-identical to the range's mixer warming in its first render
//! (`seek_restarts_items_exactly`), and no audible quantum reads more than a few quanta's worth
//! (`seek_to_first_audio_is_bounded`). A seek however deep primes at most 24,512 frames of
//! pre-roll per clipped item (`seek_to_first_audio_recorded`, wasm: 60 s into a 2× item is 97
//! priming quanta, 0.26 s at the quantum rate, where running it from its origin took 11,244;
//! eight stretched items with four effects each, about 980), not the run from each item's
//! origin a plan's `from` moved alone would need.
//!
//! **Errors.** A render or priming step that fails drops the mixer (its items were partly
//! advanced): every later render answers the same error and nothing is wanted until a seek, a
//! source (a new one, or one registered again) or a plan builds a fresh one
//! (`render_error_drops_the_mixer`).
//!
//! **Allocation.** A plan, a source and a seek allocate (the plan, the mixer, the slots: a plan
//! change, measured by `plan_swap_cost_recorded`); wants, windows and renders never do
//! (`render_never_allocates`).

pub mod arena;
pub mod window;

#[cfg(target_arch = "wasm32")]
mod abi;

use std::cell::{RefCell, RefMut};
use std::collections::BTreeMap;
use std::rc::Rc;

use fin_audio::{Mixer, PcmSource, RATE, SourceLayout, Stereo, Want, sample_at};
use fin_core::eval::{AudioPlan, PreRoll};
use fin_core::{CoreError, Rational};

use window::{SLOTS, WindowSource, Windows};

/// The render quantum: wants answer for this many frames, and a render is at most this long.
pub const QUANTUM: usize = 128;

/// The frames one priming render runs, over every item: source frames pushed through WSOLA or
/// read, or pre-roll frames run through the effects. Measured in wasm (Node 24,
/// `seek_to_first_audio_recorded`): 0.33–0.54 µs of WSOLA per source frame, a region (HOP ×
/// speed source frames) about 0.4 ms. 512 frames is 0.17–0.28 ms on average and at most one
/// region for speeds ≥ 1, inside the 0.5 ms quantum budget (§14); 1024 can take two regions at
/// 3/2 (about 0.8 ms). Below speed 1 a region is shorter, so a render can take `1 / speed` of
/// them.
pub const PRIME_STEP: usize = 512;

/// The worklet ABI's version (2: the `fin_mix_*` surface).
#[unsafe(no_mangle)]
pub extern "C" fn fin_worklet_version() -> u32 {
    2
}

/// `plan` sounded from timeline sample `position` (a seek, Batch X: spec §8.2, "Seek"): its
/// `from` there, and each item that sample clips given the `preRoll` [`PreRoll::at_seek`]
/// answers and the `from` and `sourceFrom` a range from there gives it, so the mix from a seek
/// is the export of the range from there (within D6's bound) and each clipped item runs about
/// 500 ms of pre-roll, not everything from its origin. Gain, pan and effects keep their
/// segments (the mixer reads them from where it starts).
pub fn sounded_from(plan: &AudioPlan, position: i64) -> Result<AudioPlan, CoreError> {
    let t = Rational::new(position, i64::from(RATE))?;
    let mut p = plan.clone();
    p.from = t;
    for it in &mut p.items {
        if !(it.from < t && t < it.to) {
            continue;
        }
        let Some(pre) = PreRoll::at_seek(it, t)? else {
            continue;
        };
        let local = t.checked_sub(it.from)?;
        it.source_from = it.source_from.checked_add(local.checked_mul(it.speed)?)?;
        it.from = t;
        it.pre_roll = Some(pre);
    }
    Ok(p)
}

fn invalid(message: &str) -> CoreError {
    CoreError::new("INVALID_ARGUMENT", message.to_string())
}

/// What one render did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rendered {
    /// The quantum was mixed and the position advanced.
    Mixed,
    /// Stretched items were primed; the output is silence and the position did not move.
    Priming,
}

/// The counters `fin_mix_stats` reports.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stats {
    /// Quanta mixed.
    pub quanta: u64,
    /// Renders that primed instead.
    pub priming: u64,
    /// Frames read that no slot held (zeros), over every source.
    pub underrun_frames: u64,
    pub underrun_reads: u64,
    /// Wants on a cursor past [`SLOTS`]: that item reads zeros (`PREVIEW_STALLED {what:
    /// audio, reason: cursors}`).
    pub cursor_stalls: u64,
    /// The plan index of the last item stalled for cursors.
    pub stalled_item: Option<usize>,
    /// Wants left out because the caller's buffer was too small (`fin_mix_wants`' `cap`):
    /// their items read zeros.
    pub truncated_wants: u64,
    /// Windows refused (an unknown source or slot, or more than [`window::SLOT_FRAMES`] frames).
    pub refused_windows: u64,
    /// The timeline sample the next quantum starts at.
    pub position: i64,
    /// Plan assets without a registered source (silent).
    pub missing: usize,
    /// Effects of kinds this engine does not know (skipped).
    pub skipped_effects: usize,
    /// NaN and ±inf source samples read as silence (readiness audit RENDER-2), over every
    /// mixer this worklet has built.
    pub non_finite: u64,
    /// Whether the last render primed instead of mixing (Task 14 leaves those quanta out of
    /// its p99).
    pub last_primed: bool,
}

struct Source {
    asset: String,
    windows: Rc<RefCell<Windows>>,
}

/// One mixer over one plan, fed through span slots.
pub struct Worklet {
    plan: AudioPlan,
    position: i64,
    sources: Vec<Source>,
    /// The error that dropped the mixer, until the next rebuild.
    mixer: Result<Mixer, CoreError>,
    /// The mixer's source index (sorted asset order) → source id.
    ids: Vec<usize>,
    wants: Vec<Want>,
    out: Stereo,
    stats: Stats,
}

impl Worklet {
    /// A mixer for an `AudioPlan` (JSON) from its `from`, with no sources yet.
    pub fn new(plan_json: &[u8]) -> Result<Worklet, CoreError> {
        let plan: AudioPlan = serde_json::from_slice(plan_json)
            .map_err(|e| invalid(&format!("the plan is not an AudioPlan: {e}")))?;
        let position = sample_at(plan.from)?;
        let mut w = Worklet {
            mixer: Ok(Mixer::new(&plan, BTreeMap::new())?),
            // One want per plan item at most.
            wants: Vec::with_capacity(plan.items.len()),
            plan,
            position,
            sources: Vec::new(),
            ids: Vec::new(),
            out: Stereo {
                l: Vec::with_capacity(QUANTUM),
                r: Vec::with_capacity(QUANTUM),
            },
            stats: Stats::default(),
        };
        w.rebuild()?;
        Ok(w)
    }

    /// Registers `asset`'s PCM in `layout`; its id (the same id again for the same asset). The
    /// mixer is rebuilt at the current position.
    pub fn source(&mut self, asset: &str, layout: SourceLayout) -> Result<usize, CoreError> {
        if let Some(id) = self.sources.iter().position(|s| s.asset == asset) {
            if self.sources[id].windows.borrow().layout() != layout {
                return Err(invalid("a source was registered again with another layout"));
            }
            if self.mixer.is_err() {
                self.rebuild()?;
            }
            return Ok(id);
        }
        self.sources.push(Source {
            asset: asset.to_string(),
            windows: Rc::new(RefCell::new(Windows::new(layout))),
        });
        self.rebuild()?;
        Ok(self.sources.len() - 1)
    }

    /// Restarts every item at timeline sample `sample`, exactly as a fresh mixer from there.
    pub fn seek(&mut self, sample: i64) -> Result<(), CoreError> {
        let was = self.position;
        self.position = sample;
        let r = self.rebuild();
        if r.is_err() {
            self.position = was;
        }
        r
    }

    fn rebuild(&mut self) -> Result<(), CoreError> {
        let mut map: BTreeMap<String, Box<dyn PcmSource>> = BTreeMap::new();
        for s in &self.sources {
            map.insert(
                s.asset.clone(),
                Box::new(WindowSource(Rc::clone(&s.windows))),
            );
        }
        let ids: Vec<usize> = map
            .keys()
            .map(|a| self.sources.iter().position(|s| &s.asset == a))
            .collect::<Option<_>>()
            .expect("every mapped asset is a registered source");
        let mixer = Mixer::new(&sounded_from(&self.plan, self.position)?, map);
        let mut mixer = mixer?;
        mixer.prepare(QUANTUM, PRIME_STEP);
        for (ix, &id) in ids.iter().enumerate() {
            let n = mixer.cursors(ix);
            self.sources[id].windows.borrow_mut().ensure_slots(n);
        }
        if let Ok(old) = &self.mixer {
            self.stats.non_finite += old.non_finite_total();
        }
        self.stats.missing = mixer.missing().len();
        self.stats.skipped_effects = mixer.skipped_effects().len();
        self.mixer = Ok(mixer);
        self.ids = ids;
        Ok(())
    }

    /// The reads of the next quantum, `source` being the source id: the stretchers' catch-up
    /// reads while priming, else one per active read cursor; none once the mixer failed.
    pub fn wants(&mut self) -> &[Want] {
        let cap = self.wants.capacity();
        self.wants.resize(cap, Want::default());
        let n = match &self.mixer {
            Ok(m) => match m.prime_wants_into(QUANTUM, PRIME_STEP, &mut self.wants) {
                0 => m.wants_into(QUANTUM, &mut self.wants),
                n => n,
            },
            Err(_) => 0,
        };
        self.wants.truncate(n.min(cap));
        for w in &mut self.wants {
            w.source = self.ids[w.source];
            if w.cursor >= SLOTS {
                self.stats.cursor_stalls += 1;
                self.stats.stalled_item = Some(w.item);
            }
        }
        &self.wants
    }

    /// [`Worklet::wants`], at most `cap` of them: the rest are left out and counted
    /// ([`Stats::truncated_wants`]). `cap` = [`Worklet::wants_max`] never leaves one out.
    pub fn wants_capped(&mut self, cap: usize) -> &[Want] {
        let n = self.wants().len();
        if n > cap {
            self.stats.truncated_wants += (n - cap) as u64;
        }
        &self.wants[..n.min(cap)]
    }

    /// Whether a failed render dropped the mixer (renders answer its error until a rebuild).
    pub fn failed(&self) -> bool {
        self.mixer.is_err()
    }

    /// The most wants a quantum of this plan can have: one per read cursor of every source.
    pub fn wants_max(&self) -> usize {
        match &self.mixer {
            Ok(m) => (0..self.ids.len()).map(|ix| m.cursors(ix)).sum(),
            Err(_) => 0,
        }
    }

    /// Where to write `frames` frames of source `source` from `at` for cursor `slot` (planar:
    /// `L` then `R` for stereo); `None` (counted) for an unknown source or slot, or more than
    /// [`window::SLOT_FRAMES`] frames.
    pub fn window(
        &mut self,
        source: usize,
        slot: usize,
        at: i64,
        frames: usize,
    ) -> Option<RefMut<'_, [f32]>> {
        let region = self.sources.get(source).and_then(|s| {
            RefMut::filter_map(s.windows.borrow_mut(), |w| w.window(slot, at, frames)).ok()
        });
        if region.is_none() {
            self.stats.refused_windows += 1;
        }
        region
    }

    /// Mixes the next `l.len()` (≤ [`QUANTUM`], equal to `r.len()`) frames into `l` and `r`,
    /// or primes (see the module docs). Priming is decided for a whole quantum, as the wants
    /// were, whatever `l.len()`.
    pub fn render(&mut self, l: &mut [f32], r: &mut [f32]) -> Result<Rendered, CoreError> {
        let n = l.len();
        if n != r.len() || n > QUANTUM {
            return Err(invalid(
                "a render is at most one quantum, both channels alike",
            ));
        }
        let mixer = self.mixer.as_mut().map_err(|e| e.clone())?;
        let done = if mixer.prime_wants_into(QUANTUM, PRIME_STEP, &mut []) > 0 {
            mixer.prime(QUANTUM, PRIME_STEP).map(|_| Rendered::Priming)
        } else {
            self.out.l.resize(n, 0.0);
            mixer.render(&mut self.out).map(|()| Rendered::Mixed)
        };
        match done {
            Ok(Rendered::Priming) => {
                l.fill(0.0);
                r.fill(0.0);
                self.stats.priming += 1;
                self.stats.last_primed = true;
            }
            Ok(Rendered::Mixed) => {
                l.copy_from_slice(&self.out.l);
                r.copy_from_slice(&self.out.r);
                self.position = mixer.position();
                self.stats.quanta += 1;
                self.stats.last_primed = false;
            }
            // The items were partly advanced (`Mixer::render`): drop the mixer.
            Err(ref e) => {
                self.stats.non_finite += mixer.non_finite_total();
                self.mixer = Err(e.clone());
            }
        }
        done
    }

    /// The counters, with the underruns summed over the sources.
    pub fn stats(&self) -> Stats {
        let mut s = self.stats.clone();
        s.position = self.position;
        if let Ok(m) = &self.mixer {
            s.non_finite += m.non_finite_total();
        }
        for src in &self.sources {
            let w = src.windows.borrow();
            s.underrun_frames += w.underrun_frames;
            s.underrun_reads += w.underrun_reads;
        }
        s
    }
}

//! The worklet's view of each source (6F Decision 14): up to [`SLOTS`] **span slots** per
//! source, one per active read cursor, each holding at most [`SLOT_FRAMES`] canonical frames
//! that JS copied from the asset's ring right before the quantum that reads them.
//!
//! [`WindowSource`] is the mixer's [`PcmSource`] for that asset. It reads its slots only: a
//! read is served from the slots that hold its frames, and every frame no slot holds is a zero
//! counted as an **underrun** (never silent: the scheduler stalls video on it,
//! `PREVIEW_STALLED {what: audio}`). Any slot may serve any read, because every slot of a source
//! holds frames of the same immutable PCM.
//!
//! **No allocation** after [`Windows::ensure_slots`]: a slot's buffer is sized once, a window
//! only moves its span, and a read writes into the mixer's own, pre-reserved buffer.

use std::cell::RefCell;
use std::rc::Rc;

use fin_audio::channels::Canonical;
use fin_audio::{PcmSource, SourceLayout, Stereo};
use fin_core::CoreError;

/// Span slots per source: one per concurrent read cursor; a 17th cursor on one asset stalls
/// its item (`PREVIEW_STALLED {what: audio, reason: cursors}`).
pub const SLOTS: usize = 16;
/// A slot's capacity in frames: one second at 48 kHz.
pub const SLOT_FRAMES: usize = 48_000;

/// One span slot: source frames `[at, at + frames)`, planar (`L` then `R` for stereo).
struct Slot {
    at: i64,
    frames: usize,
    data: Vec<f32>,
}

impl Slot {
    fn end(&self) -> i64 {
        self.at + self.frames as i64
    }
}

/// The slots of one source and its underrun counters.
pub struct Windows {
    layout: SourceLayout,
    slots: Vec<Slot>,
    /// Frames read that no slot held (served as zeros).
    pub underrun_frames: u64,
    /// Reads with at least one such frame.
    pub underrun_reads: u64,
}

fn channels(layout: SourceLayout) -> usize {
    match layout {
        SourceLayout::Mono => 1,
        SourceLayout::Stereo => 2,
    }
}

impl Windows {
    pub fn new(layout: SourceLayout) -> Windows {
        Windows {
            layout,
            slots: Vec::new(),
            underrun_frames: 0,
            underrun_reads: 0,
        }
    }

    pub fn layout(&self) -> SourceLayout {
        self.layout
    }

    /// The slots allocated so far.
    pub fn slots(&self) -> usize {
        self.slots.len()
    }

    /// Allocates slots up to `n` (at most [`SLOTS`]); empty until a window fills them. This is
    /// the only allocation of a source, made when a plan or a source is set.
    pub fn ensure_slots(&mut self, n: usize) {
        let ch = channels(self.layout);
        while self.slots.len() < n.min(SLOTS) {
            self.slots.push(Slot {
                at: 0,
                frames: 0,
                data: vec![0.0; ch * SLOT_FRAMES],
            });
        }
    }

    /// Moves slot `slot` to source frames `[at, at + frames)` and returns the planar region JS
    /// fills (`frames` of `L`, then `frames` of `R` for stereo). `None` (nothing changes) for a
    /// slot that does not exist or more than [`SLOT_FRAMES`] frames.
    pub fn window(&mut self, slot: usize, at: i64, frames: usize) -> Option<&mut [f32]> {
        let ch = channels(self.layout);
        if frames > SLOT_FRAMES || at.checked_add(frames as i64).is_none() {
            return None;
        }
        let s = self.slots.get_mut(slot)?;
        s.at = at;
        s.frames = frames;
        Some(&mut s.data[..ch * frames])
    }

    /// Source frames `[at, at + n)` of channel `c` into `dst` (`dst.len() == n`): from the slots
    /// holding them, zeros elsewhere. Returns the frames no slot held.
    fn serve(&self, c: usize, at: i64, dst: &mut [f32]) -> usize {
        let end = at + dst.len() as i64;
        let mut p = at;
        let mut missing = 0;
        while p < end {
            // The slot holding `p` that reaches furthest, else the next slot to start.
            let mut best: Option<&Slot> = None;
            let mut next = end;
            for s in &self.slots {
                if s.frames == 0 {
                    continue;
                }
                if s.at <= p && p < s.end() {
                    if best.is_none_or(|b| s.end() > b.end()) {
                        best = Some(s);
                    }
                } else if s.at > p {
                    next = next.min(s.at);
                }
            }
            let i = (p - at) as usize;
            match best {
                Some(s) => {
                    let stop = s.end().min(end);
                    let k = (stop - p) as usize;
                    let from = c * s.frames + (p - s.at) as usize;
                    dst[i..i + k].copy_from_slice(&s.data[from..from + k]);
                    p = stop;
                }
                None => {
                    let k = (next - p) as usize;
                    dst[i..i + k].fill(0.0);
                    missing += k;
                    p = next;
                }
            }
        }
        missing
    }
}

/// `out` as `frames` frames in `layout`, keeping its allocation when it already has that layout
/// (the mixer's buffers are pre-reserved in their source's layout, `Mixer::prepare`).
fn shape(out: &mut Canonical, layout: SourceLayout, frames: usize) {
    match (layout, &mut *out) {
        (SourceLayout::Mono, Canonical::Mono(m)) => m.resize(frames, 0.0),
        (SourceLayout::Stereo, Canonical::Stereo(s)) => {
            s.l.resize(frames, 0.0);
            s.r.resize(frames, 0.0);
        }
        (SourceLayout::Mono, _) => *out = Canonical::Mono(vec![0.0; frames]),
        (SourceLayout::Stereo, _) => *out = Canonical::Stereo(Stereo::silence(frames)),
    }
}

/// The mixer's source for one asset: its [`Windows`], shared with the worklet that fills them.
pub struct WindowSource(pub Rc<RefCell<Windows>>);

impl PcmSource for WindowSource {
    fn layout(&self) -> SourceLayout {
        self.0.borrow().layout
    }

    fn read(&mut self, at: i64, frames: usize, out: &mut Canonical) -> Result<(), CoreError> {
        let mut w = self.0.borrow_mut();
        shape(out, w.layout, frames);
        let missing = match out {
            Canonical::Mono(m) => w.serve(0, at, m),
            Canonical::Stereo(s) => {
                // Both channels share each slot's span, so they miss the same frames.
                let missing = w.serve(0, at, &mut s.l);
                w.serve(1, at, &mut s.r);
                missing
            }
        };
        if missing > 0 {
            w.underrun_frames += missing as u64;
            w.underrun_reads += 1;
        }
        Ok(())
    }
}

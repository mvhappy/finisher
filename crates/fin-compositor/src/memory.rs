//! The compositor's memory policy (6D Decision 11, Task 15 re-check): one definition both
//! compositors take their limits from.
//!
//! - **The frame's working set** ([`Ledger`]): the shared walk charges, before anything is
//!   allocated, an upper bound of every texture the GPU compositor holds at once: the frame's
//!   accumulation pair and output target; a transition's upper pair (at the root for the whole
//!   frame when one opens there, inside a group for the group's life, both charged up front);
//!   each open group's pair; every picture upload (held until the frame ends: the queue writes
//!   it before the frame's passes run, so it cannot be handed out twice); and one draw's
//!   intermediates (the picture's mip levels, every stage pass, the processed picture's
//!   levels, a blend scratch target), which the GPU returns to its pool once the draw is
//!   recorded. A draw that would take the working set past
//!   [`frame_cap`] is not drawn, nor a group whose pair and own draw would not fit when it is
//!   met (or whose own draw no longer fits at its pop, after its children's uploads): `MEDIA_LIMIT
//!   {limit: gpuMemory, bytes, budget}` (`drawn: false`). The decision depends on the plan and
//!   the output size alone. The GPU's texture pool enforces the same cap on what it really
//!   hands out, as a backstop. **What is guaranteed:** every step the walk cannot refuse (the
//!   frame's own pair and output, the root's upper pair) is charged before the first draw, and
//!   the walk's bound covers what the pool hands out (a debug assertion checks it on every GPU
//!   render), so whenever the frame's own textures fit the cap, which they do at every output
//!   size under the real caps, the backstop does not fire and the GPU and the reference refuse
//!   the same layers (checked by the parity sweep in `tests/memory.rs`). Below that (test caps
//!   only) the GPU cannot make the frame and answers `MEDIA_LIMIT`, while the reference
//!   renders it with every layer refused. A draw's stage inputs (a mask's matte, `r8unorm`; a
//!   LUT, `rgba16float` 3D; one per `Arc`, `stage_inputs`) are uploads from the same pool, held
//!   for the frame and charged with the picture's ([`input_bytes`]); a mask's alpha, choke and
//!   feather passes are stage passes like any other, at their format's bytes ([`stage_bytes`]; a
//!   part picture's at its matte domain's size when that is larger than the processed one),
//!   an adjustment layer's mask chain charged beside its effects'. A blended clip (6D Decision
//!   26) uploads its second frame too (held for the frame, [`upload_bytes`]), and its mix reads
//!   two ingested frames ([`blend_bytes`], one draw's intermediates; the mix's output is the
//!   draw's level 0). Not charged, and small: the staging memory `queue.write_texture` holds
//!   for an upload until the frame is submitted (about once more each upload; the 4:2:0 charge
//!   covers it, the RGBA one does not), the readback buffer the compositor keeps, and each
//!   pass's uniform buffer.
//! - **What a pool keeps between frames** ([`retained_cap`]): when a frame ends the pool evicts
//!   its least recently used textures until what it keeps is under the cap, so a sequence of
//!   frames with changing sizes cannot grow it; a steady sequence under the cap allocates
//!   nothing after its first frame.
//! - **The caps, from measurements** (lavapipe, debug build, Task 15 re-check; the pool's peak
//!   of handed-out bytes, then the walk's bound, at 3840 × 2160 output from 4K I420 clips): a
//!   clip alone 212 MB (bound 354 MB); with `colorAdjust`, `lut` and `blur` 477 MB (708 MB); a
//!   dissolve between two such clips 622 MB (874 MB); a two-deep stack of full-frame 4K groups
//!   with that dissolve and the effects inside the inner one 912 MB (1,206 MB). So
//!   [`FRAME_CAP_4K`] = 2 GiB is 1.8× the heaviest bound (2.4× its real peak); a third
//!   full-frame level with effects would pass it. After those frames the pool owned 245, 510,
//!   523 and (evicted) 481 MB, so [`RETAINED_CAP_4K`] = 512 MiB (537 MB) keeps a one-level 4K
//!   look's whole working set for reuse. Both scale with the output's area above 4K (8K: 8
//!   and 2 GiB), never below the 4K values.
//! - **The reference** takes the same decisions from the same walk; its own buffers are the
//!   `f32` twins of the GPU's (16 bytes a texel instead of 8, one accumulation instead of a
//!   pair, temporaries freed after each draw), so it holds at most about twice the bound.

use fin_media::Size;

use std::sync::Arc;

use crate::stages::pass::execute;
use crate::stages::{StageChain, StageInput};

/// The frame cap at or below 3840 × 2160 output.
pub const FRAME_CAP_4K: u64 = 2 << 30;
/// What a pool keeps between frames at or below 3840 × 2160 output.
pub const RETAINED_CAP_4K: u64 = 512 << 20;
/// Bytes of an `rgba16float` texel (accumulations, levels, stage passes).
pub const ACC_TEXEL: u64 = 8;
/// Bytes of an `rgba8unorm` texel (the output target).
pub const OUT_TEXEL: u64 = 4;

const UHD: u64 = 3840 * 2160;

fn scaled(base: u64, out: Size) -> u64 {
    let px = px(out);
    if px <= UHD {
        base
    } else {
        (u128::from(base) * u128::from(px) / u128::from(UHD)) as u64
    }
}

/// The frame cap at output `out`: [`FRAME_CAP_4K`], scaled with the output's area above 4K.
pub fn frame_cap(out: Size) -> u64 {
    #[cfg(feature = "testing")]
    if let Some((frame, _)) = testing::caps() {
        return frame;
    }
    scaled(FRAME_CAP_4K, out)
}

/// What a pool keeps between frames at output `out` ([`RETAINED_CAP_4K`], scaled likewise).
pub fn retained_cap(out: Size) -> u64 {
    #[cfg(feature = "testing")]
    if let Some((_, retained)) = testing::caps() {
        return retained;
    }
    scaled(RETAINED_CAP_4K, out)
}

/// Texels of `size`.
pub fn px(size: Size) -> u64 {
    u64::from(size.width) * u64::from(size.height)
}

/// Every mip level of a picture of `size` down to 1 × 1, `rgba16float`.
pub fn chain_bytes(size: Size) -> u64 {
    let (mut w, mut h) = (size.width.max(1), size.height.max(1));
    let mut total = 0;
    loop {
        total += u64::from(w) * u64::from(h) * ACC_TEXEL;
        if w == 1 && h == 1 {
            return total;
        }
        w = w.div_ceil(2);
        h = h.div_ceil(2);
    }
}

/// A bound of a picture's upload textures (4:2:0 planes of up to 16 bits, or RGBA8).
pub fn upload_bytes(size: Size) -> u64 {
    4 * (u64::from(size.width) + 1) * (u64::from(size.height) + 1)
}

/// The two ingested frames a blended clip's mix reads (6D Decision 26), `rgba16float` at the
/// picture's `size`; the mix writes the draw's level 0, already in [`draw_bytes`].
pub fn blend_bytes(size: Size) -> u64 {
    2 * px(size) * ACC_TEXEL
}

/// A bound of one draw's intermediates: the levels of a source of `size`, each stage pass of
/// `chain` and the processed picture's levels, and a blend scratch target of the accumulation
/// (`target`) it draws onto. An adjustment layer's chain alone (its input is the
/// accumulation) is `stage_bytes`.
pub fn draw_bytes(size: Size, chain: &StageChain, target: Size) -> u64 {
    chain_bytes(size) + stage_bytes(chain) + px(target) * ACC_TEXEL
}

/// A bound of `chain`'s pass targets (each charged at the processed size, or its own when it
/// is larger: a part picture's matte alpha, extended over its display box, and its choke and
/// feather passes; at its format's bytes a texel) and the processed picture's levels.
pub fn stage_bytes(chain: &StageChain) -> u64 {
    if chain.is_empty() {
        return 0;
    }
    let processed = chain.context.processed;
    let mut passes = 0u64;
    execute(
        &chain.stages,
        processed,
        processed,
        |s| *s,
        |step| {
            passes += px(step.size).max(px(processed)) * step.pass.format.texel_bytes();
            step.size
        },
    );
    passes + chain_bytes(processed)
}

/// A bound of the stage inputs `chain`'s passes upload (each `Arc` once): a matte's luma at a
/// byte a texel, a LUT's `size³` `rgba16float` texels.
pub fn input_bytes(chain: &StageChain) -> u64 {
    let mut seen: Vec<*const ()> = Vec::new();
    let mut total = 0;
    for i in chain
        .stages
        .iter()
        .flat_map(|s| &s.passes)
        .flat_map(|p| &p.inputs)
    {
        let (ptr, bytes) = match i {
            StageInput::Matte(m) => (Arc::as_ptr(m).cast::<()>(), px(m.size)),
            StageInput::Lut3d(l) => (
                Arc::as_ptr(l).cast::<()>(),
                u64::from(l.size).pow(3) * ACC_TEXEL,
            ),
            // A track matte's composite is charged by the walk as it is made.
            StageInput::Picture(_) | StageInput::Track(_) => continue,
        };
        if !seen.contains(&ptr) {
            seen.push(ptr);
            total += bytes;
        }
    }
    total
}

/// An accumulation pair of `size`.
pub fn pair_bytes(size: Size) -> u64 {
    2 * px(size) * ACC_TEXEL
}

/// The frame's working set as the walk charges it (see the module docs).
#[derive(Debug, Clone, Default)]
pub(crate) struct Ledger {
    cap: u64,
    live: u64,
    peak: u64,
}

impl Ledger {
    /// A frame at `out`: its accumulation pair and output target, and with `opens` (a
    /// transition opens at the root) the upper pair, are held from the start, as a group's
    /// second pair is charged when it is entered: root transitions open and close one after
    /// another, so the frame needs one upper pair at most. Never refused: they fit the real
    /// caps at every output size (`tests/memory.rs`); below them every draw is refused.
    pub(crate) fn new(out: Size, opens: bool) -> Ledger {
        let live = pair_bytes(out) * (1 + u64::from(opens)) + px(out) * OUT_TEXEL;
        Ledger {
            cap: frame_cap(out),
            live,
            peak: live,
        }
    }

    pub(crate) fn cap(&self) -> u64 {
        self.cap
    }

    /// The most the frame held.
    pub(crate) fn peak(&self) -> u64 {
        self.peak
    }

    /// Holds `held` bytes (until [`Ledger::free`]) and, for the moment, `transient` more:
    /// refused (nothing held) with the bytes it would reach when that passes the cap.
    pub(crate) fn take(&mut self, held: u64, transient: u64) -> Result<(), u64> {
        let total = self.live + held + transient;
        if total > self.cap {
            return Err(total);
        }
        self.live += held;
        self.peak = self.peak.max(total);
        Ok(())
    }

    pub(crate) fn free(&mut self, held: u64) {
        self.live -= held;
    }
}

/// Test-only caps (feature `testing`): the walk and the GPU pool of renders inside
/// [`testing::with_caps`] on this thread use them instead of the measured ones.
#[cfg(feature = "testing")]
pub mod testing {
    use std::cell::Cell;

    thread_local! {
        static CAPS: Cell<Option<(u64, u64)>> = const { Cell::new(None) };
    }

    pub(crate) fn caps() -> Option<(u64, u64)> {
        CAPS.with(Cell::get)
    }

    /// Runs `f` with a frame cap of `frame` and a retained cap of `retained` bytes.
    pub fn with_caps<T>(frame: u64, retained: u64, f: impl FnOnce() -> T) -> T {
        struct Reset(Option<(u64, u64)>);
        impl Drop for Reset {
            fn drop(&mut self) {
                CAPS.with(|c| c.set(self.0));
            }
        }
        let _reset = Reset(CAPS.with(|c| c.replace(Some((frame, retained)))));
        f()
    }
}

//! The worklet module's exports (Frozen interfaces): one [`Worklet`] and one [`Arena`] per wasm
//! instance. An `AudioWorkletGlobalScope` runs one thread, so the instance's state is a plain
//! global; nothing here is reentrant.
//!
//! Integers are wasm `i32`/`u32`; a 64-bit sample or source frame travels as `(lo: u32, hi:
//! i32)`. Errors are negative: `-1` no plan, `-2` an invalid argument, `-3` a mixer error
//! (`fin_mix_error` gives its code and message).
//!
//! **Guards** (6F Task 7 review S2): a null or misaligned pointer, overlapping output channels
//! and a length whose byte size overflows answer `-2` before anything is read or written.
//! Whether a pointer lies in this instance's arena is not tracked: JS passes the regions
//! `fin_arena_alloc` gave it.

use std::cell::UnsafeCell;

use fin_audio::SourceLayout;
use fin_core::CoreError;

use super::arena::Arena;
use super::{QUANTUM, Rendered, Worklet};

const NO_PLAN: i32 = -1;
const INVALID: i32 = -2;
const FAILED: i32 = -3;

#[derive(Default)]
struct State {
    arena: Arena,
    worklet: Option<Worklet>,
    error: String,
}

struct Global(UnsafeCell<Option<State>>);

// SAFETY: wasm32 without the `atomics` feature has one thread (6F Decision 14: the worklet's
// memory is not shared), so the cell is never reached from two threads.
unsafe impl Sync for Global {}

static STATE: Global = Global(UnsafeCell::new(None));

fn state() -> &'static mut State {
    // SAFETY: one thread (above), and every export takes the reference once and drops it on
    // return, so no two `&mut` to the state are alive at once.
    unsafe { (*STATE.0.get()).get_or_insert_with(State::default) }
}

fn failed(st: &mut State, e: CoreError) -> i32 {
    st.error = format!("{}: {}", e.code, e.message);
    FAILED
}

fn at(lo: u32, hi: i32) -> i64 {
    (i64::from(hi) << 32) | i64::from(lo)
}

/// Non-null and aligned for `T`.
fn usable<T>(p: *const T) -> bool {
    !p.is_null() && p.is_aligned()
}

/// `len` bytes from `p` as a slice: empty for `len` 0 whatever `p`, `None` for a null `p`.
///
/// # Safety
/// A non-null `p` is readable for `len` bytes of this instance.
unsafe fn bytes<'a>(p: *const u8, len: u32) -> Option<&'a [u8]> {
    if len == 0 {
        return Some(&[]);
    }
    // SAFETY: non-null (checked) and the caller's contract.
    (!p.is_null()).then(|| unsafe { std::slice::from_raw_parts(p, len as usize) })
}

/// The byte range `[p, p + n × size_of::<T>())` of `n` `T`s; `None` when it wraps.
fn span<T>(p: *const T, n: usize) -> Option<(usize, usize)> {
    let a = p as usize;
    Some((a, a.checked_add(n.checked_mul(size_of::<T>())?)?))
}

/// A region of `len` bytes in the bump arena, valid until `fin_arena_reset`.
#[unsafe(no_mangle)]
pub extern "C" fn fin_arena_alloc(len: u32) -> u32 {
    state().arena.alloc(len as usize) as u32
}

/// Forgets every arena region.
#[unsafe(no_mangle)]
pub extern "C" fn fin_arena_reset() {
    state().arena.reset();
}

/// Replaces the mixer with one for the `AudioPlan` JSON at `[ptr, ptr + len)`, from its `from`
/// and with no sources (register them again with `fin_mix_source`).
///
/// # Safety
/// `[ptr, ptr + len)` is readable memory of this instance (an arena region).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fin_mix_new(ptr: *const u8, len: u32) -> i32 {
    let st = state();
    // SAFETY: the caller's contract.
    let Some(json) = (unsafe { bytes(ptr, len) }) else {
        return INVALID;
    };
    match Worklet::new(json) {
        Ok(w) => {
            st.worklet = Some(w);
            0
        }
        Err(e) => {
            st.worklet = None;
            failed(st, e)
        }
    }
}

/// Registers the asset whose UTF-8 id is at `[ptr, ptr + len)` with `layout` (1 mono, 2
/// stereo); its source id.
///
/// # Safety
/// As `fin_mix_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fin_mix_source(ptr: *const u8, len: u32, layout: u32) -> i32 {
    let st = state();
    let layout = match layout {
        1 => SourceLayout::Mono,
        2 => SourceLayout::Stereo,
        _ => return INVALID,
    };
    // SAFETY: the caller's contract.
    let Some(id) = (unsafe { bytes(ptr, len) }) else {
        return INVALID;
    };
    let Ok(asset) = std::str::from_utf8(id) else {
        return INVALID;
    };
    let Some(w) = st.worklet.as_mut() else {
        return NO_PLAN;
    };
    match w.source(asset, layout) {
        Ok(id) => id as i32,
        Err(e) => failed(st, e),
    }
}

/// Writes the next quantum's wants at `out` as `i32` quintuples `{source, cursor, at_lo, at_hi,
/// frames}`, at most `cap` of them, and answers how many it wrote (`n ≤ cap`). Wants past `cap`
/// are left out (their items read zeros) and counted in the stats (`truncatedWants`); a `cap`
/// of `fin_mix_wants_max()` never leaves one out. A `cap` of 0 writes nothing, counts nothing
/// and answers how many there are.
///
/// # Safety
/// `out` is writable for `5 × cap` `i32`s of this instance (any pointer when `cap` is 0).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fin_mix_wants(out: *mut i32, cap: u32) -> i32 {
    let region = (cap as usize)
        .checked_mul(5)
        .and_then(|words| span(out, words))
        .filter(|&(a, b)| b - a <= isize::MAX as usize);
    if cap > 0 && (region.is_none() || !usable(out)) {
        return INVALID;
    }
    let Some(w) = state().worklet.as_mut() else {
        return NO_PLAN;
    };
    if cap == 0 {
        return i32::try_from(w.wants().len()).unwrap_or(i32::MAX);
    }
    let wants = w.wants_capped(cap as usize);
    // SAFETY: non-null and aligned (checked), the size fits (checked), and the caller's
    // contract.
    let out = unsafe { std::slice::from_raw_parts_mut(out, 5 * cap as usize) };
    for (want, o) in wants.iter().zip(out.as_chunks_mut::<5>().0) {
        *o = [
            want.source as i32,
            want.cursor as i32,
            want.at as u32 as i32,
            (want.at >> 32) as i32,
            want.frames as i32,
        ];
    }
    wants.len() as i32
}

/// The most wants one quantum of the current plan can have (a `cap` for `fin_mix_wants` that
/// never leaves one out); `-1` with no plan. It changes with `fin_mix_new`, `fin_mix_source`
/// and `fin_mix_seek`.
#[unsafe(no_mangle)]
pub extern "C" fn fin_mix_wants_max() -> i32 {
    match state().worklet.as_ref() {
        Some(w) => i32::try_from(w.wants_max()).unwrap_or(i32::MAX),
        None => NO_PLAN,
    }
}

/// Where to write `frames` canonical frames of source `source` from source frame `at` into span
/// slot `slot` (< 16): planar, `frames` `f32`s of `L` then (stereo) `frames` of `R`. `0` when
/// refused (counted in the stats).
#[unsafe(no_mangle)]
pub extern "C" fn fin_mix_window(
    source: u32,
    slot: u32,
    at_lo: u32,
    at_hi: i32,
    frames: u32,
) -> u32 {
    let Some(w) = state().worklet.as_mut() else {
        return 0;
    };
    match w.window(
        source as usize,
        slot as usize,
        at(at_lo, at_hi),
        frames as usize,
    ) {
        Some(mut region) => region.as_mut_ptr() as u32,
        None => 0,
    }
}

/// Mixes the next `frames` (≤ 128) frames into `out_l` and `out_r`: `0` mixed, `1` primed
/// (silence written, the position unchanged: call wants, windows and render again).
///
/// `-2` for a null or misaligned channel, or channels that overlap.
///
/// # Safety
/// `out_l` and `out_r` are writable for `frames` `f32`s each.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fin_mix_render(out_l: *mut f32, out_r: *mut f32, frames: u32) -> i32 {
    let n = frames as usize;
    if n > QUANTUM || !usable(out_l) || !usable(out_r) {
        return INVALID;
    }
    let (Some((l0, l1)), Some((r0, r1))) = (span(out_l, n), span(out_r, n)) else {
        return INVALID;
    };
    if n > 0 && l0 < r1 && r0 < l1 {
        return INVALID;
    }
    let st = state();
    let Some(w) = st.worklet.as_mut() else {
        return NO_PLAN;
    };
    // A dropped mixer: its error was formatted once, when it failed.
    if w.failed() {
        return FAILED;
    }
    // SAFETY: non-null, aligned and disjoint (checked), and the caller's contract.
    let (l, r) = unsafe {
        (
            std::slice::from_raw_parts_mut(out_l, frames as usize),
            std::slice::from_raw_parts_mut(out_r, frames as usize),
        )
    };
    match w.render(l, r) {
        Ok(Rendered::Mixed) => 0,
        Ok(Rendered::Priming) => 1,
        Err(e) => failed(st, e),
    }
}

/// Restarts every item at timeline sample `(lo, hi)`, exactly as a fresh mixer from there.
#[unsafe(no_mangle)]
pub extern "C" fn fin_mix_seek(sample_lo: u32, sample_hi: i32) -> i32 {
    let st = state();
    let Some(w) = st.worklet.as_mut() else {
        return NO_PLAN;
    };
    match w.seek(at(sample_lo, sample_hi)) {
        Ok(()) => 0,
        Err(e) => failed(st, e),
    }
}

/// The words `fin_mix_stats` writes.
const STATS_WORDS: usize = 15;

/// Writes the counters at `out` as 15 `u32`s: quanta, priming, underrun frames, underrun reads,
/// cursor stalls, the last stalled item + 1 (0: none), refused windows, position lo, position hi,
/// missing sources, skipped effects, truncated wants, non-finite source samples read as silence
/// (RENDER-2), whether the last render primed (1) or mixed (0), and this layout's word count
/// (15). Answers 15; `-2` for a null, misaligned or wrapping `out`.
///
/// # Safety
/// `out` is writable for 15 `u32`s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fin_mix_stats(out: *mut u32) -> i32 {
    if !usable(out) || span(out, STATS_WORDS).is_none() {
        return INVALID;
    }
    let Some(w) = state().worklet.as_ref() else {
        return NO_PLAN;
    };
    let s = w.stats();
    let sat = |v: u64| u32::try_from(v).unwrap_or(u32::MAX);
    let words: [u32; STATS_WORDS] = [
        sat(s.quanta),
        sat(s.priming),
        sat(s.underrun_frames),
        sat(s.underrun_reads),
        sat(s.cursor_stalls),
        s.stalled_item.map_or(0, |i| sat(i as u64 + 1)),
        sat(s.refused_windows),
        s.position as u32,
        (s.position >> 32) as u32,
        sat(s.missing as u64),
        sat(s.skipped_effects as u64),
        sat(s.truncated_wants),
        sat(s.non_finite),
        u32::from(s.last_primed),
        STATS_WORDS as u32,
    ];
    // SAFETY: non-null and aligned (checked), and the caller's contract.
    unsafe { std::ptr::copy_nonoverlapping(words.as_ptr(), out, STATS_WORDS) };
    STATS_WORDS as i32
}

/// Copies the last error (`"<CODE>: <message>"`, UTF-8) to `out`, at most `cap` bytes; answers
/// its full length (a `cap` of 0 only asks it); `-2` for a null `out` with a `cap`.
///
/// # Safety
/// `out` is writable for `cap` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fin_mix_error(out: *mut u8, cap: u32) -> i32 {
    if cap > 0 && out.is_null() {
        return INVALID;
    }
    let e = state().error.as_bytes();
    let n = e.len().min(cap as usize);
    if n > 0 {
        // SAFETY: non-null (checked) and the caller's contract.
        unsafe { std::ptr::copy_nonoverlapping(e.as_ptr(), out, n) };
    }
    i32::try_from(e.len()).unwrap_or(i32::MAX)
}

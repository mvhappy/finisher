//! The worklet build's `extern "C"` surface over a bump arena: the mixer for the
//! `AudioWorkletGlobalScope`, importing nothing (no `TextDecoder`, no `fetch`).

/// The worklet ABI's version: the one export the worklet build is asserted to have until the
/// mixer's `fin_mix_*` surface lands (Task 7).
#[unsafe(no_mangle)]
pub extern "C" fn fin_worklet_version() -> u32 {
    1
}

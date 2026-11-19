//! The AV1 stateless decoder on hostile input: framing checks, the trimmed parser and the AV1
//! state machine over a recording backend (`fin_codecs::testing::fuzz::run_av1`).
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = fin_codecs::testing::fuzz::run_av1(data);
});

//! The DXVA buffer filling (6B-2 Task 12) on hostile input: framing checks, the trimmed
//! parser and the VP9 or AV1 state machine (options bit 2) over a recording backend that
//! assembles every picture's DXVA buffers and checks them
//! (`fin_codecs::testing::fuzz::run_dxva`).
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = fin_codecs::testing::fuzz::run_dxva(data);
});

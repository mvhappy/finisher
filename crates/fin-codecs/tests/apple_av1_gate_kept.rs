//! The VideoToolbox AV1 gate keeps only a definite answer (issue #228): a "no decoder" status
//! is kept for the process, any other failure is tried once more and answers no that time only,
//! so a passing failure does not route AV1 to dav1d for good on one side of a plan. Its own test
//! binary: the gate's answer is kept per process, and this forces it.

#![cfg(target_os = "macos")]

use fin_codecs::apple::{av1_decode_available, testing};

/// `kVTVideoDecoderNotAvailableNowErr` and `kVTCouldNotFindVideoDecoderErr`.
const NOT_AVAILABLE_NOW: i32 = -12913;
const NO_DECODER: i32 = -12906;

/// Asks the gate: its answer and the session checks the ask made.
fn ask() -> (bool, u64) {
    let before = testing::av1_session_checks();
    let yes = av1_decode_available();
    (yes, testing::av1_session_checks() - before)
}

#[test]
fn only_a_definite_no_is_kept() {
    assert!(
        testing::fail_av1_session_probe(NOT_AVAILABLE_NOW),
        "the gate was asked first"
    );
    if !testing::av1_hardware_decode() {
        eprintln!(
            "skipped: VTIsHardwareDecodeSupported('av01') says no here, so the gate never makes a \
             session"
        );
        return;
    }

    // A passing failure: tried once more, answered no, not kept; the next ask checks again.
    assert_eq!(ask(), (false, 2));
    assert_eq!(testing::av1_gate_kept(), None);
    assert_eq!(ask(), (false, 2));

    // A definite "no decoder": one check, kept, and no more checks once the session would open.
    assert!(testing::fail_av1_session_probe(NO_DECODER));
    assert_eq!(ask(), (false, 1));
    assert_eq!(testing::av1_gate_kept(), Some(false));
    assert!(!testing::fail_av1_session_probe(0));
    assert_eq!(ask(), (false, 0));

    // After a passing failure, the real session check's answer is kept (yes on an M3 or later,
    // no in a VM with no AV1 decoder).
    testing::forget_av1_gate();
    assert!(testing::fail_av1_session_probe(NOT_AVAILABLE_NOW));
    assert_eq!(ask(), (false, 2));
    assert!(testing::fail_av1_session_probe(0));
    let (yes, checks) = ask();
    assert_eq!(checks, 1);
    assert_eq!(testing::av1_gate_kept(), Some(yes));
    assert_eq!(ask(), (yes, 0));
}

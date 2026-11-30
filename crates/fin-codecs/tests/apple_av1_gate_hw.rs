//! The VideoToolbox AV1 gate's true path (issue #228): off a VM, the gate's answer is
//! `VTIsHardwareDecodeSupported('av01')`'s, so a macOS that stops making a session for the
//! probe's `av1C` fails here on real hardware instead of quietly routing AV1 to dav1d. Its own
//! test binary: `apple_av1_gate` forces the session check to fail for its whole process.

#![cfg(target_os = "macos")]

use fin_codecs::apple::{av1_decode_available, testing};

#[test]
fn off_a_vm_the_gate_is_the_hardware_answer() {
    match testing::in_vm() {
        Some(false) => {}
        Some(true) => {
            eprintln!(
                "skipped: a VM (kern.hv_vmm_present is 1), where VideoToolbox may say it decodes \
                 AV1 in hardware with no decoder to make a session with"
            );
            return;
        }
        None => {
            eprintln!("skipped: kern.hv_vmm_present could not be read");
            return;
        }
    }
    assert_eq!(av1_decode_available(), testing::av1_hardware_decode());
}

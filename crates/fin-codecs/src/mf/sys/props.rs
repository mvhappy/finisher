//! An encoder MFT's properties (`ICodecAPI`). The property GUIDs are never named here: the
//! caller passes them (`mf/codecapi.rs` names the encoder ones, `check-encoder-call-sites`).

use windows::Win32::Media::MediaFoundation::ICodecAPI;
use windows::Win32::System::Variant::VARIANT;
use windows::core::GUID;

use super::com::Hr;

pub(crate) struct CodecApi(pub(super) ICodecAPI);

// SAFETY: the encoder MFTs' `ICodecAPI` is the MFT's own free-threaded object of the
// multithreaded apartment; one thread uses it at a time (its encoder session's).
unsafe impl Send for CodecApi {}

impl CodecApi {
    fn set(&self, key: &GUID, v: VARIANT) -> Result<(), Hr> {
        // SAFETY: a live `ICodecAPI`, a property GUID and a VARIANT that lives through the call.
        unsafe { self.0.SetValue(key, &v) }.map_err(|e| e.code().0)
    }

    pub(crate) fn set_u32(&self, key: &GUID, v: u32) -> Result<(), Hr> {
        self.set(key, VARIANT::from(v))
    }

    pub(crate) fn set_u64(&self, key: &GUID, v: u64) -> Result<(), Hr> {
        self.set(key, VARIANT::from(v))
    }

    /// Whether the encoder supports `key` at all.
    pub(crate) fn supports(&self, key: &GUID) -> bool {
        // SAFETY: a live `ICodecAPI` and a property GUID.
        unsafe { self.0.IsSupported(key) }.is_ok()
    }
}

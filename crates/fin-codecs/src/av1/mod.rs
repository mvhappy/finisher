//! Software AV1 (spec §6.4): dav1d decode, SVT-AV1 encode (both built from pinned submodules).

mod backends;
#[allow(unsafe_code)]
mod dav1d_ffi;
mod decode;
mod svt;
#[allow(unsafe_code)]
mod svt_ffi;

pub use backends::{DEFAULT_PRESET, Dav1dBackend, SvtBackend};
/// dav1d's sequence header parser (`av1C` records here; VideoToolbox reads an AV1 stream's
/// colour with it).
#[cfg(target_os = "macos")]
pub(crate) use dav1d_ffi::parse_sequence_header;
pub use decode::{Dav1dDecoder, DecodeThreads, MAX_PIXELS};
#[cfg(feature = "testing")]
pub use svt::SvtKnobs;
#[cfg(feature = "testing")]
pub(crate) use svt::{Av1EncoderConfig, Av1Rc, open_av1_fixture_encoder};

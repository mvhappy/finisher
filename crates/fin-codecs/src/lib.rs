//! Codecs (sub-project 6 spec §6, §18): `VideoDecoder`/`VideoEncoder` traits, the software AV1
//! backend (dav1d decode, SVT-AV1 encode) in 6A, platform backends from 6B, backend choice
//! under the encoder policy (`registry`), encoder sessions with `ENCODER_HUNG` (`hung`), the
//! capability probe and `FrameReader` (random access by presentation index); 6B-2's stateless
//! decoder core (`stateless`, no `unsafe`) and hardware decoder sessions with `DECODER_HUNG`
//! (`session_decode`). Linked only by
//! `fin-workers`. `unsafe` lives only in `av1/dav1d_ffi.rs`, `av1/svt_ffi.rs`,
//! `audio/opus.rs`, `audio/aac_linux.rs` and `vpx/ffi.rs` (Linux; `vpx/` on x86_64 and aarch64),
//! `apple/sys.rs` with its submodules (macOS), `mf/sys.rs` with its submodules and
//! `d3d11va/sys/` (Windows), each module marked
//! `#[allow(unsafe_code)]`: `unsafe_code` is denied elsewhere, and every `unsafe` block
//! carries a `// SAFETY:` comment (`clippy::undocumented_unsafe_blocks`).

#![deny(unsafe_code)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(target_os = "macos")]
pub mod apple;
pub mod audio;
pub mod av1;
mod config;
// D3D11VA (6B-2 Batch W): its device logic is portable and tested with a fake on every OS; the
// Windows calls live in `d3d11va/sys/` (`#[cfg(windows)]`). Public to tests only until the
// backend registers (Tasks 12–13).
#[cfg(feature = "testing")]
pub mod d3d11va;
#[cfg(not(feature = "testing"))]
#[allow(dead_code, unused_imports)]
mod d3d11va;
pub mod fit;
#[cfg(feature = "testing")]
pub mod fixture;
mod frame;
mod hung;
#[cfg(windows)]
pub mod mf;
pub mod probe;
mod quality_env;
mod reader;
mod registry;
mod session_decode;
// The stateless decoders (6B-2 Tasks 5–7): used by `d3d11va` (Task 12) and, later, `vaapi`
// (#18); public to tests only.
#[cfg(feature = "testing")]
pub mod stateless;
#[cfg(not(feature = "testing"))]
#[allow(dead_code, unused_imports)]
mod stateless;
#[cfg(feature = "testing")]
pub mod testing;
mod traits;
/// libvpx's VP9 decoder (6B-2 Task 9), Linux x86_64 and aarch64 (#376), where `fin-vpx-sys`
/// builds it.
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
pub mod vpx;

pub use audio::{
    AudioConfig, AudioDecoder, AudioEncoder, AudioEncoderConfig, AudioLimits, AudioReader,
    AudioShare, DecodedAudio, EncodedLength, open_audio_decoder, open_audio_encoder,
};
pub use av1::{DEFAULT_PRESET, DecodeThreads};
pub use config::{
    AdapterBinding, DecoderConfig, EXPORT_HANG_FLOOR, EncoderConfig, FIXTURE_HANG_DEADLINE, Gop,
    RateControl, StreamDesc,
};
pub use frame::{DecodedFrame, EncodedPacket, Plane, RawFrame};
pub use hung::scale::{
    hang_scale, scaled_hang_deadline, set_hang_scale_source, vm_gate_check_deadline,
};
pub use hung::{EncoderSession, FallbackNote, FallbackReason, Fed, HUNG_FRAMES, Output};
pub use quality_env::quality_env;
pub use reader::FrameReader;
pub use registry::{
    DecoderBackend, EncoderBackend, OpenToken, ProbeResult, open_decoder, open_encoder,
};
pub use session_decode::{
    DeadlineRule, DecoderFactory, DecoderHangs, DecoderSession, LocalDecoder, OpenLocal,
    device_removed, is_device_removed, is_gpu_hang, opens_in_session, stalled,
};
pub use traits::{BackendId, VideoDecoder, VideoEncoder};

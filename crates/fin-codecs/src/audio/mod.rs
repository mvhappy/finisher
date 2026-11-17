//! Audio codecs (6C plan Decisions 3, 8–10, 22, 24): the decoder and encoder traits, backend
//! choice under the audio encoder policy (`registry`, the only place that opens an audio
//! encoder), the symphonia and libopus backends, AAC-LC on Linux (symphonia and vo-aacenc), AAC
//! through the OS codec (`os`: AudioToolbox on macOS), MP4
//! audio through `fin-container`, and [`AudioReader`], which hands out a file's audio at its own
//! rate and channel layout. Nothing here resamples or downmixes: `fin-codecs` never links
//! `fin-audio`; the worker converts (`audio_src.rs`).

// The AudioSpecificConfig and `esds` records (parsing and writing, no codec): Linux's own AAC
// code, macOS's AudioToolbox and Media Foundation's AAC on Windows (Task 16) read them.
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
mod aac_config;
// Finisher's own AAC code: Linux only (Decision 9).
#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
mod aac_linux;
mod caf_pakt;
mod mp4;
mod ogg_opus;
#[allow(unsafe_code)]
mod opus;
mod opus_head;
#[cfg(any(target_os = "macos", windows))]
pub(crate) mod os;
mod reader;
mod registry;
mod sniff;
mod symphonia;
#[cfg(feature = "testing")]
pub mod testing;
mod traits;
mod trim;

pub use reader::{AudioLimits, AudioReader};
pub use registry::{AudioOpenToken, open_audio_decoder, open_audio_encoder};
pub use traits::{
    AudioConfig, AudioDecoder, AudioEncoder, AudioEncoderConfig, DecodedAudio, EncodedLength,
    SymphoniaParams,
};

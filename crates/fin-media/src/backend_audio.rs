//! Audio codec backends and the audio encoder policy (6C plan Decisions 10 and 24), beside the
//! video table of [`crate::backend`].
//!
//! [`audio_encoder_allowed`] is **the one function** that decides which class may encode audio
//! for a purpose: `fin_codecs::open_audio_encoder` filters its candidates through it and no other
//! code opens an audio encoder (`scripts/check-encoder-call-sites.mjs`). The rule mirrors owner
//! decision 9: exports, QA renders and mattes take `os`, `software` and `plugin` encoders, never
//! `gpu` (there is no GPU audio encoder today, so one appearing later is refused for them);
//! proxies take every class.

use fin_core::CoreError;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::backend::{EncodePurpose, PolicyReason, VendorClass};
use crate::format::AudioCodec;

/// An audio codec profile a capability row is about, beyond the codec's base one (a row without
/// one is the codec as a whole: for AAC, AAC-LC).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum AudioProfile {
    /// HE-AAC and HE-AAC v2 (SBR, PS): decoded by the OS codec on macOS (AudioToolbox), by the
    /// codec plugin on Linux (6C Decision 9).
    HeAac,
}

/// One audio backend: its name (a `MEDIA_BACKENDS` entry, Decision 24), its class and what it
/// can decode and encode at most on the platforms it is built for.
#[derive(Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AudioBackendEntry {
    pub name: &'static str,
    pub class: VendorClass,
    pub decode: &'static [AudioCodec],
    pub encode: &'static [AudioCodec],
    /// The profiles beyond the base one it also decodes (of the codecs in `decode`); every
    /// encoder encodes the base profile only.
    pub decode_profiles: &'static [AudioProfile],
}

#[cfg(any(target_os = "linux", target_os = "macos", windows))]
use AudioCodec::Aac;
use AudioCodec::{Alac, Flac, Mp3, Opus, Pcm, Vorbis};

/// What symphonia decodes on this target: AAC-LC only on Linux (Decision 9: Finisher's own AAC
/// code is compiled for Linux only; macOS and Windows decode AAC with the OS codec).
#[cfg(target_os = "linux")]
const SYMPHONIA_DECODES: &[AudioCodec] = &[Pcm, Flac, Alac, Mp3, Vorbis, Aac];
#[cfg(not(target_os = "linux"))]
const SYMPHONIA_DECODES: &[AudioCodec] = &[Pcm, Flac, Alac, Mp3, Vorbis];

/// The audio backends built for this target, OS codecs first (the encoder registry's order).
pub static AUDIO_BACKENDS: &[AudioBackendEntry] = &[
    // AudioToolbox (Task 15): AAC-LC, HE-AAC and HE-AAC v2 decode, AAC-LC encode; the OS codec.
    #[cfg(target_os = "macos")]
    AudioBackendEntry {
        name: "audiotoolbox",
        class: VendorClass::Os,
        decode: &[Aac],
        encode: &[Aac],
        decode_profiles: &[AudioProfile::HeAac],
    },
    AudioBackendEntry {
        name: "symphonia",
        class: VendorClass::Software,
        decode: SYMPHONIA_DECODES,
        encode: &[],
        decode_profiles: &[],
    },
    // vo-aacenc, AAC-LC encode on Linux only (Task 14, Decision 12).
    #[cfg(target_os = "linux")]
    AudioBackendEntry {
        name: "vo-aacenc",
        class: VendorClass::Software,
        decode: &[],
        encode: &[Aac],
        decode_profiles: &[],
    },
    // Media Foundation's AAC decoder and encoder MFTs, Windows only (Task 16, Decision 24's
    // names): AAC-LC and HE-AAC decode, AAC-LC encode; the OS's own, so `os`.
    #[cfg(windows)]
    AudioBackendEntry {
        name: "mediafoundation",
        class: VendorClass::Os,
        decode: &[Aac],
        encode: &[Aac],
        decode_profiles: &[AudioProfile::HeAac],
    },
    // libopus 1.6.1 built from source on every target (Task 13).
    AudioBackendEntry {
        name: "libopus",
        class: VendorClass::Software,
        decode: &[Opus],
        encode: &[Opus],
        decode_profiles: &[],
    },
];

/// The stereo bitrates Media Foundation's AAC encoder takes (`MF_MT_AUDIO_AVG_BYTES_PER_SECOND`
/// × 8, AAC Profile level 2), measured on Windows 11 build 26300 at 44.1 and 48 kHz: the export
/// choice refuses another for `mediafoundation` (exports are stereo), and `fin-codecs` opens
/// the encoder with the same set (6C Task 16).
pub const MEDIAFOUNDATION_AAC_STEREO_BITRATES: &[u32] =
    &[96_000, 128_000, 160_000, 192_000, 256_000, 320_000];

/// Whether the encoder backend `name` takes `codec` at `bitrate` (stereo): every backend but
/// Media Foundation's AAC encoder takes what the template bounds allow.
pub fn encodes_at(name: &str, codec: AudioCodec, bitrate: u32) -> bool {
    !(name == "mediafoundation" && codec == AudioCodec::Aac)
        || MEDIAFOUNDATION_AAC_STEREO_BITRATES.contains(&bitrate)
}

/// The audio backend called `name`.
pub fn audio_backend(name: &str) -> Option<&'static AudioBackendEntry> {
    AUDIO_BACKENDS.iter().find(|b| b.name == name)
}

/// Why [`audio_encoder_allowed`] refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioPolicyRefusal {
    pub reason: PolicyReason,
    pub class: VendorClass,
    pub codec: AudioCodec,
    pub purpose: EncodePurpose,
}

impl AudioPolicyRefusal {
    /// `CODEC_UNAVAILABLE` for an audio encode the policy refuses on `backend`.
    pub fn to_error(&self, backend: &str) -> CoreError {
        let name = |v: serde_json::Value| v.as_str().unwrap_or_default().to_string();
        let (codec, purpose, reason, class) = (
            name(json!(self.codec)),
            name(json!(self.purpose)),
            name(json!(self.reason)),
            name(json!(self.class)),
        );
        CoreError::new(
            "CODEC_UNAVAILABLE",
            format!("{backend} may not encode {codec} for {purpose} ({reason})"),
        )
        .with_details(json!({
            "codec": codec, "direction": "encode", "purpose": purpose,
            "backend": backend, "class": class, "reason": reason,
        }))
        .with_fix("exports use the OS's own or a software encoder; the codec plugin adds more")
    }
}

/// Whether an audio encoder of `class` may encode `codec` for `purpose` (Decision 10):
/// `Export`, `QaRender` and `Matte` refuse `gpu`; `Proxy` (and a test fixture) take every class.
pub fn audio_encoder_allowed(
    class: VendorClass,
    codec: AudioCodec,
    purpose: EncodePurpose,
) -> Result<(), AudioPolicyRefusal> {
    if class == VendorClass::Gpu && purpose.distributed() {
        return Err(AudioPolicyRefusal {
            reason: PolicyReason::GpuForDistributed,
            class,
            codec,
            purpose,
        });
    }
    Ok(())
}

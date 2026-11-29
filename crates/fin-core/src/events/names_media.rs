//! The media engine's name tables (sub-project 6, 6A Task 14), referenced from
//! [`super::names::TABLES`]: the codecs and backends the `job.done` media object, the
//! `media.capabilities` event and `render.stats` name (and the event's profiles and audio
//! codecs, 6B-1 Task 19). A value outside a table reads as
//! `"other"`; the tables grow with the backends (6B–6G) without a version bump.
//!
//! Backend names are the static names of `fin-codecs`' backends and `wgpu`'s API names;
//! adapter and driver *name strings* are never recorded (spec §15), only numeric ids.

use serde::{Deserialize, Deserializer, Serialize};

use super::class::Name;
use super::names::NameTable;

/// Video codecs (`fin-media`'s `VideoCodec`, camel case) and `none` (a job that decoded
/// nothing): a capability row's and an encoder's `codec`. An audio job's `job.done.media.codec`
/// is in [`MEDIA_AUDIO_CODECS`] instead ([`job_media_codec`]).
pub static MEDIA_CODECS: NameTable = NameTable::new(
    "MEDIA_CODECS",
    &["av1", "h264", "hevc", "vp9", "vp8", "prores", "none"],
);

/// Video codec profiles (`fin-media`'s `jobs::Profile`, camel case) and audio ones
/// (`jobs::AudioProfile`: `heAac`): a capability row's `profile` (`other` is the table's own
/// fallback).
pub static MEDIA_PROFILES: NameTable = NameTable::new(
    "MEDIA_PROFILES",
    &[
        "baseline",
        "main",
        "high",
        "main10",
        "profile0",
        "profile2",
        "high10",
        "high422",
        "main422_10",
        "proRes422",
        "proRes4444",
        "heAac",
    ],
);

/// Audio codecs (`fin-media`'s `AudioCodec`, camel case): the capability report's audio rows
/// and an audio job's (`media.pcm`, `media.waveform`, `media.listen`) `job.done.media.codec`
/// (6C plan Task 22; `pcm` also for a feed read back from the cache).
pub static MEDIA_AUDIO_CODECS: NameTable = NameTable::new(
    "MEDIA_AUDIO_CODECS",
    &[
        "aac", "opus", "mp3", "flac", "alac", "pcm", "ac3", "eac3", "vorbis",
    ],
);

/// Decode and encode backends (spec §6.1; the vendor class of each is [`backend_class`])
/// and the GPU APIs of the compositor (`wgpu`'s, lower case); `cpu` is a compositor stage
/// computed on the CPU instead (the proxy's scale on a software adapter, #113). `none` is a job
/// that used no backend of that kind.
pub static MEDIA_BACKENDS: NameTable = NameTable::new(
    "MEDIA_BACKENDS",
    &[
        // `software`
        "dav1d",
        "svt-av1",
        "libvpx",
        "libopus",
        "symphonia",
        "vo-aacenc",
        // `os`
        "videotoolbox",
        "audiotoolbox",
        // 6A's placeholder for Media Foundation: never emitted; 6B-1 names `mf-ms` and `mf-hw`.
        "mediafoundation",
        // Microsoft's own Media Foundation MFTs (6B-1 plan Decision 3).
        "mf-ms",
        // `gpu`
        // A GPU vendor's hardware MFT (6B-1 plan Decision 3; no vendor id reported is `gpu` too).
        "mf-hw",
        // Microsoft's AVC DX12 encoder MFT (`VEN_1414`) on the GPU (6B-1 OD2, 6E Task 33).
        "mf-dx12",
        "vaapi",
        "d3d11va",
        "nvdec",
        "nvenc",
        // `plugin`
        "ffmpeg",
        // The compositor's GPU APIs.
        "vulkan",
        "metal",
        "dx12",
        "gl",
        "browserwebgpu",
        // A compositor stage computed on the CPU (`scale::cpu`).
        "cpu",
        "none",
    ],
);

/// Who provides a backend (spec §6.1): the export-encoder policy and the capability report key
/// on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BackendClass {
    Os,
    Gpu,
    Software,
    Plugin,
    /// A GPU API (the compositor's), `cpu`, or a backend not in [`MEDIA_BACKENDS`].
    Other,
}

/// The vendor class of the backend `name`.
pub fn backend_class(name: &str) -> BackendClass {
    match name {
        "dav1d" | "svt-av1" | "libvpx" | "libopus" | "symphonia" | "vo-aacenc" => {
            BackendClass::Software
        }
        "videotoolbox" | "audiotoolbox" | "mediafoundation" | "mf-ms" => BackendClass::Os,
        "mf-hw" | "mf-dx12" | "vaapi" | "d3d11va" | "nvdec" | "nvenc" => BackendClass::Gpu,
        "ffmpeg" => BackendClass::Plugin,
        _ => BackendClass::Other,
    }
}

pub fn media_codec<'de, D: Deserializer<'de>>(d: D) -> Result<Name, D::Error> {
    Ok(MEDIA_CODECS.get_or_other(&String::deserialize(d)?))
}

pub fn media_backend<'de, D: Deserializer<'de>>(d: D) -> Result<Name, D::Error> {
    Ok(MEDIA_BACKENDS.get_or_other(&String::deserialize(d)?))
}

/// `job.done.media.codec`: a video codec ([`MEDIA_CODECS`], `none` included) or an audio one
/// ([`MEDIA_AUDIO_CODECS`]); the two tables share no name.
pub fn job_media_codec<'de, D: Deserializer<'de>>(d: D) -> Result<Name, D::Error> {
    let s = String::deserialize(d)?;
    Ok(MEDIA_CODECS
        .get(&s)
        .unwrap_or_else(|| MEDIA_AUDIO_CODECS.get_or_other(&s)))
}

pub fn media_audio_codec<'de, D: Deserializer<'de>>(d: D) -> Result<Name, D::Error> {
    Ok(MEDIA_AUDIO_CODECS.get_or_other(&String::deserialize(d)?))
}

pub fn opt_media_profile<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Name>, D::Error> {
    Ok(Option::<String>::deserialize(d)?.map(|s| MEDIA_PROFILES.get_or_other(&s)))
}

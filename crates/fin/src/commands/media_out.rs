//! The `media` group's answers (arch D54 outputs, #325 Task 4c), as the server's media
//! services send them: [`super::run`] forwards each answer as it is, `fin media caps` adds its
//! `guidance` lines. A cached kind (`proxy`, `thumbs`, `pcm`, `wave`) answers one shape, its
//! entry `ready` or `making`, `cached` whether it was in the cache before the call and `job` the
//! job making it (`null` for a hit or when the server's own background job does, #571 item 19). A job's result is the worker's
//! (`fin-media`'s `ProxyResult`, `PcmResult`, `WaveResult`, `ProbeDeepResult`), whose top
//! level is spelled out here; `fin` does not depend on `fin-media`, so its parts are mirrors
//! (`media_wire_out`, `media_result_out`).

use fin_core::events::payloads::JobEncoder;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::commands::media_pcm::RecipeArg;
use crate::commands::media_proxy::{CodecArg, TierArg};

/// `fin media caps`: the capability report (`fin-media`'s `MediaCapabilities`, with each
/// hardware encoder's `exportQuality` added by the server), `requalifying` (`--requalify`: the
/// check's job) and one `guidance` line per gap. The rows are `fin-media`'s `CodecCaps`,
/// `AudioCodecCaps`, `EncoderCaps`, `ExcludedEncoder` and `DroppedDecoder`, `gpu` its
/// `GpuAdapter` and `workerInfo` its `WorkerInfo` (the report's `worker`; #571: `worker` is a
/// sandbox profile's state elsewhere). Every part is typed by its mirror (`media_wire_out`,
/// `media_result_out`; #740), with the keys #771 renamed as the answer names them.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CapsOutput {
    pub codecs: Vec<crate::commands::media_wire_out::results::CodecCaps>,
    pub audio_codecs: Vec<crate::commands::media_wire_out::results::AudioCodecCaps>,
    pub encoders: Vec<crate::commands::media_wire_out::results::EncoderCaps>,
    /// Hardware encoders that failed their test clip (absent when none did).
    #[serde(default)]
    pub excluded: Option<Vec<crate::commands::media_wire_out::ExcludedEncoder>>,
    /// Platform decoders whose fixture failed or timed out (absent when none did).
    #[serde(default)]
    pub dropped: Option<Vec<crate::commands::media_wire_out::DroppedDecoder>>,
    /// A timeout left something out (absent when the answer is final).
    #[serde(default)]
    pub provisional: Option<bool>,
    /// `null`: no adapter can be opened, so nothing renders.
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub gpu: Option<crate::commands::media_wire_out::results::GpuAdapter>,
    pub worker_info: crate::commands::media_wire_out::WorkerInfo,
    /// `--requalify`: the job checking the hardware encoders' export quality again.
    #[serde(default)]
    pub requalifying: Option<String>,
    pub guidance: Vec<String>,
}

/// `fin media probe`: the decode-level probe (`fin-media`'s `ProbeDeepResult`). `backend`,
/// `class`, `hw` and `firstFrame` are present exactly when `decodable`; otherwise `failure`
/// says why.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProbeOutput {
    pub asset: String,
    pub fingerprint: String,
    /// The video track's codec (`fin-media`'s `VideoCodec`: `av1`, `h264`, `hevc`, …).
    pub codec: String,
    pub decodable: bool,
    /// The decoder's backend (`dav1d`, `videotoolbox`, …).
    #[serde(default)]
    pub backend: Option<String>,
    /// Its vendor class (`fin-media`'s `VendorClass`: `os`, `gpu`, `software`, `plugin`).
    #[serde(default)]
    pub class: Option<String>,
    #[serde(default)]
    pub hw: Option<bool>,
    /// The container's HDR metadata, else the SEI's (`fin-media`'s `HdrInfo`).
    #[serde(default)]
    pub hdr: Option<crate::commands::media_wire_out::results::HdrInfo>,
    /// `container`, `sei` or `containerAndSei`.
    #[serde(default)]
    pub hdr_source: Option<String>,
    #[serde(default)]
    pub first_frame: Option<FirstFrame>,
    #[serde(default)]
    pub failure: Option<ProbeFailure>,
    /// The job's `job.done` `media` object, when diagnostics were on at the worker.
    #[serde(default)]
    pub media: Option<ProbeMedia>,
}

/// The probe job's worker diagnostics: `fin_core`'s `JobMedia` (the `job.done` `media`
/// object) as the answer names it, its `resolution` bucket as `resolutionClass`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProbeMedia {
    pub codec: String,
    pub backend: String,
    pub hw: bool,
    /// The largest frame's class (`sd`, `hd720`, `hd1080`, `qhd`, `uhd4k`, `uhd8k`).
    pub resolution_class: String,
    pub frames: u32,
    pub rt_factor_milli: u32,
    pub cache_hit: bool,
    /// `copy` or `zeroCopy`.
    pub copy_path: String,
    #[serde(default)]
    pub encoder: Option<JobEncoder>,
}

/// The first decoded picture (`fin-media`'s `FirstFrame`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FirstFrame {
    pub width: u32,
    pub height: u32,
    /// `fin-media`'s `PixelFormat` (`nv12`, `p010`, `i420`, …).
    pub format: String,
}

/// Why the first frame did not decode (`fin-media`'s `ProbeFailure`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProbeFailure {
    pub code: String,
    pub message: String,
    /// The decoder error's details (a `Value` in `ProbeFailure` too).
    #[serde(default)]
    pub details: Option<crate::registry_output::Object>,
    /// The class the server stamps on the wire from its catalogue (`FinError.class`, #323 Task 3b).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
}

/// A cached entry's state: in the cache, or a job making it.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
pub enum EntryState {
    Ready,
    Making,
}

/// `fin media proxy`: the proxy's entry; `result` once a job made it (`--no-wait` and a cache
/// hit have none).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProxyOutput {
    pub asset: String,
    pub tier: TierArg,
    pub codec: CodecArg,
    pub key: String,
    pub state: EntryState,
    /// It was in the cache before the call (#571 item 19).
    pub cached: bool,
    /// The job making it; `null` for a cache hit or the server's own job.
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub job: Option<String>,
    #[serde(default)]
    pub result: Option<ProxyResult>,
}

/// The job's result for the asset (`fin-media`'s `ProxyResult`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProxyResult {
    pub key: String,
    pub tier: TierArg,
    pub codec: CodecArg,
    /// The encoder's backend (`svt-av1`, `videotoolbox`, `mf-hw`, …).
    pub backend: String,
    /// Its vendor class (`fin-media`'s `VendorClass`).
    pub class: String,
    /// The decoder's backend.
    pub decoder_name: String,
    pub frames: u64,
    pub bytes: u64,
    /// The proxy's coded size.
    pub dimensions: FrameSize,
    /// How an HDR source was brought to SDR: `os` or `shader`.
    #[serde(default)]
    pub tone_mapped: Option<String>,
    #[serde(default)]
    pub fell_back: Option<Vec<ProxyFallback>>,
    #[serde(default)]
    pub audio: Option<ProxyAudio>,
    #[serde(default)]
    pub audio_skipped: Option<ProxyAudioSkipped>,
}

/// A width and height in pixels (`fin-media`'s `Size`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FrameSize {
    pub width: u32,
    pub height: u32,
}

/// One move of the encode to another encoder (`fin-media`'s `ProxyFallback`); `reason`:
/// `openFailed` or `hung`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProxyFallback {
    pub from: String,
    pub to: String,
    pub reason: String,
}

/// The proxy's audio track (`fin-media`'s `ProxyAudio`): `opus`, bits a second, the encoder's
/// delay in samples.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProxyAudio {
    pub codec: String,
    pub bitrate: u32,
    pub priming: u32,
}

/// Why the source's audio is not in the proxy (`fin-media`'s `ProxyAudioSkipped`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProxyAudioSkipped {
    pub code: String,
}

/// `fin media status`: each proxy tier of the asset (`fin-media`'s `ProxyStatus`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StatusOutput {
    pub asset: String,
    pub fingerprint: String,
    pub tiers: Vec<TierStatus>,
}

/// One tier (`fin-media`'s `ProxyTierStatus`): its entry, the job making it or the failed
/// job's error `code`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TierStatus {
    pub tier: TierArg,
    pub state: TierState,
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub codec: Option<CodecArg>,
    #[serde(default)]
    pub job: Option<String>,
    #[serde(default)]
    pub code: Option<String>,
}

/// A proxy tier's state.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
pub enum TierState {
    Ready,
    Making,
    Failed,
    None,
}

/// `fin media thumbs`: the entry; `result.files` (each file's name and bytes) when it is ready.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ThumbsOutput {
    pub asset: String,
    pub mode: ThumbsMode,
    pub key: String,
    pub state: EntryState,
    /// It was in the cache before the call (#571 item 19).
    pub cached: bool,
    /// The job making it; `null` for a cache hit or the server's own job.
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub job: Option<String>,
    #[serde(default)]
    pub result: Option<ThumbsResult>,
}

/// The thumbnails' entry once ready: its files (`result`, as the other kinds', #571 item 20).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ThumbsResult {
    pub files: Vec<EntryFile>,
}

/// `--at` (`thumbs`) or `--strip`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
pub enum ThumbsMode {
    Thumbs,
    Strip,
}

/// A file of a cache entry (`media.url` makes a URL of one).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EntryFile {
    pub name: String,
    pub bytes: u64,
}

/// `fin media pcm`: the feed's entry; `result` once a job made it.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PcmOutput {
    pub asset: String,
    pub recipe: RecipeArg,
    pub key: String,
    pub state: EntryState,
    /// It was in the cache before the call (#571 item 19).
    pub cached: bool,
    /// The job making it; `null` for a cache hit or the server's own job.
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub job: Option<String>,
    #[serde(default)]
    pub result: Option<PcmResult>,
    /// The entry's length in frames at the feed's rate, on a ready answer, a cache hit's too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frames: Option<u64>,
    /// The entry's chunk count (`chunk-NNNNNN.f32`), on a ready answer, a cache hit's too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chunks: Option<u32>,
}

/// The job's result for the asset (`fin-media`'s `PcmResult`): `frames` at the feed's rate.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PcmResult {
    pub key: String,
    pub recipe: RecipeArg,
    /// `mono` or `stereo`.
    pub layout: String,
    pub frames: u64,
    pub chunks: u32,
    pub decoder: PcmDecoder,
    pub source_rate: u32,
    pub source_channels: u16,
    pub bytes: u64,
}

/// The backend that decoded the source, and its vendor class (`fin-media`'s `PcmDecoder`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PcmDecoder {
    pub backend: String,
    pub class: String,
}

/// `fin media wave`: the peaks' entry, `levels` the samples per peak of each level (finest
/// first); `result` once a job made it.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WaveOutput {
    pub asset: String,
    pub key: String,
    pub levels: Vec<u32>,
    pub state: EntryState,
    /// It was in the cache before the call (#571 item 19).
    pub cached: bool,
    /// The job making it; `null` for a cache hit or the server's own job.
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub job: Option<String>,
    #[serde(default)]
    pub result: Option<WaveResult>,
}

/// The job's result for the asset (`fin-media`'s `WaveResult`): `levelsTotal` how many, `frames`
/// of the 48 kHz signal, `from` `pcm48` or `decode`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WaveResult {
    pub key: String,
    pub levels_total: u32,
    pub frames: u64,
    pub bytes: u64,
    pub from: String,
}

#[cfg(test)]
#[path = "media_out_tests.rs"]
mod tests;

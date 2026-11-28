//! The media feature's error codes (#323): seeded from the old exit tables, with the comments
//! they stood under there; details typed in Task 4c (`media/{probe,checks,export,export_warnings,devices}.rs`).
//! `ENCODE_FAILED`, `PREVIEW_SESSION_CLOSED` and `WORKER_PROTOCOL` stay `Open` (see their rows).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::Class::*;
use crate::{Details, Entry};

#[path = "media/cache.rs"]
mod cache;
#[path = "media/checks.rs"]
mod checks;
#[path = "media/devices.rs"]
mod devices;
#[path = "media/export.rs"]
mod export;
#[path = "media/export_warnings.rs"]
mod export_warnings;
#[path = "media/probe.rs"]
mod probe;
pub use cache::*;
pub use checks::*;
pub use devices::*;
pub use export::*;
pub use export_warnings::*;
pub use probe::*;

const F: &str = "media";

pub const CODES: &[Entry] = &[
    Entry::typed::<UnsupportedContainer>(F, Validation),
    // A media file `fin-container` refuses (sub-project 6 spec §17), beside
    // UNSUPPORTED_CONTAINER: what the file is, not how the request was made.
    Entry::typed::<UnsupportedTransform>(F, Validation),
    Entry::typed::<MediaCorrupt>(F, Validation),
    Entry::typed::<MediaLimit>(F, Validation),
    // An SVG the sanitiser refuses, or whose `media.svgCheck` crashed, hung or ran out of
    // memory (6D Decision 13), at `asset.probe`.
    Entry::typed::<SvgUnsafe>(F, Validation),
    Entry::typed::<SvgInvalid>(F, Validation),
    // A Lottie template whose `media.templateCheck` failed: thorvg refused it, or it crashed,
    // hung or ran out of memory (6D Decisions 17 and 27), at `asset.probe` and at commit.
    Entry::typed::<TemplateInvalid>(F, Validation),
    // An asset's content changed between a request and the job that serves it (6B-1 Task 11:
    // `media.probeDeep`'s fingerprint check).
    Entry::typed::<AssetChanged>(F, Validation),
    // Arch D40: an asset whose root has no folder here, and one with no whole-file hash yet.
    Entry::typed::<AssetRootUnmapped>(F, Validation),
    Entry::typed::<AssetHashMissing>(F, Validation),
    // A look's or export's destination is not writable or lies inside `.finisher/` or
    // `assets/` (spec §17): the request names it.
    Entry::typed::<ExportDestination>(F, Validation),
    // What an export refuses (6E Task 14, Decision 9): an original missing, a layer, a caption,
    // a matte, a LUT, a template it cannot draw (`TEMPLATE_INVALID`, above), a rev the store can no longer read, a format
    // template that does not parse, an audio effect the mixer does not know.
    Entry::typed::<OriginalsMissing>(F, Validation),
    Entry::typed::<CaptionsUnmeasured>(F, Validation),
    Entry::typed::<MatteMissing>(F, Validation),
    Entry::typed::<LutInvalid>(F, Validation),
    Entry::typed::<LayerUnavailable>(F, Validation),
    Entry::typed::<RevUnavailable>(F, Validation),
    Entry::typed::<FormatTemplateInvalid>(F, Validation),
    Entry::typed::<AudioEffectUnavailable>(F, Validation),
    // No container-parse permit freed within its wait (audit-p review S3): other probes hold
    // them, or a stalled volume does; retry (`details.permits`, `waitedMs`, `stalled`, `path`).
    // Also finisherd's limiter for originals (#218): a call on a stalled volume, or under a mount
    // where one is stuck (`reason: "stalled"`, `path`, `mount`), or no place in its budget in time
    // (`reason: "busy"`, `waitedMs`, `budget`).
    Entry::typed::<MediaBusy>(F, Unavailable),
    // The compositor's GPU (sub-project 6 spec §17): no adapter, not even a software one; the
    // device was lost; an allocation failed. 5C retries the last two on a fresh worker.
    Entry::typed::<GpuUnavailable>(F, Unavailable),
    Entry::typed::<GpuDeviceLost>(F, Unavailable),
    Entry::typed::<GpuOutOfMemory>(F, Unavailable),
    // No decoder for an asset's codec, profile or bit depth on this machine (spec §17;
    // `fin asset reprobe --deep`, 6B-1 Task 11): `details.codec`, `failure`.
    Entry::typed::<CodecUnavailable>(F, Unavailable),
    // An encoder stopped producing output twice in one job, or with no other encoder left
    // (6B-1 plan Decision 20): `details.backend`, `details.adapter` (numeric ids or null).
    Entry::typed::<EncoderHung>(F, Unavailable),
    // A hardware decoder (D3D11VA) stopped answering twice in one job, or with no other decoder
    // left (6B-2 plan Decision 9): `details.backend`, `details.adapter`. A removed device is
    // `GPU_UNAVAILABLE {reason: deviceRemoved}` from the decoder, which its session handles as
    // a hang.
    Entry::typed::<DecoderHung>(F, Unavailable),
    // The media cache could not take or keep an entry (6B-1 plan Decision 12): its volume is
    // full (`details.reason: full`, `freeBytes`, `neededBytes`; the job fails without a retry),
    // or its directory or index failed (`reason: io | index`).
    Entry::typed::<CacheIo>(F, Unavailable),
    // The proxy a consumer needs is being made (6B-1 Task 14): `details.asset`, `tier`, `job`.
    Entry::typed::<ProxyUnavailable>(F, Unavailable),
    // A job's mapped file failed `fin-shm`'s checks (a link, a hard link, a special file, a
    // size against its ring header or cap, a truncation while read; sub-project 6 spec §17):
    // the job failed, not the request.
    Entry::typed::<ShmRefused>(F, Unavailable),
    // An SVG's `media.svgCheck` could not run (6D Task 14: no media worker, the queue full,
    // cancelled, a staging failure), at `asset.probe`: `details.reason`; retry later.
    Entry::typed::<SvgUnchecked>(F, Unavailable),
    // A Lottie template's `media.templateCheck` could not run (6D Decision 27: no media worker,
    // the queue full, cancelled, the wait out), at `asset.probe` or at commit: retry later.
    Entry::typed::<TemplateUnchecked>(F, Unavailable),
    // 6E Task 14: no encoder here serves an export's template (fix: the codec plugin, or
    // `av1-web`), and an export's encode or verification failed.
    Entry::typed::<ExportTemplateUnsupported>(F, Unavailable),
    // 6E Task 35 (owner decision 2026-11-28): an H.264 export written at a level above the one
    // its template derives, the smallest its measured stream fits (a warning in the report,
    // classed as the other report warnings are).
    Entry::typed::<LevelRaised>(F, Internal),
    // Open (Task 4c): its ~40 sites (the fin-codecs backends, the worker's verify and I/O
    // wrappers) disagree on field types: `cause` is a code string (`proxy_audio.rs`) or a nested
    // error's details (`render.rs`, `render_verify.rs`); `video`/`audio` are booleans for
    // `reason: tracks` and strings or null for `reason: editList`.
    Entry::open(F, "ENCODE_FAILED", Unavailable),
    // No matte producer runs on this server (6D Task 17, `media.matte.encode`): sub-project 8's
    // plugins bring them; a test-hooks build has its own.
    Entry::typed::<MatteProducerUnavailable>(F, Unavailable),
    // Text that needs a font no pin of the project provides (Decision 35): an error for an
    // SVG asset, a warning elsewhere. Raised before the catalogue knew it; admitted untyped (#323).
    Entry::typed::<FontUnpinned>(F, Internal),
    Entry::typed::<FontMissing>(F, Internal),
    // 6F Global Constraints: the browser preview stalled (a notice, never thrown).
    Entry::typed::<PreviewStalled>(F, Unavailable),
    // 6F Global Constraints: the browser lacks what the preview engine needs (`mount` refuses).
    Entry::typed::<PreviewUnsupported>(F, Unavailable),
    // Raised before the catalogue knew them (#100, #669): rows at the class they had, `internal`
    // (exit 6), details `Open`; another class is a listed break (D39).
    Entry::typed::<AudioNonFinite>(F, Internal),
    Entry::typed::<AudioStretchExtreme>(F, Internal),
    Entry::typed::<ColourProfileUnsupported>(F, Internal),
    Entry::typed::<DecodeFailed>(F, Internal),
    Entry::typed::<ExportAspectFit>(F, Internal),
    Entry::typed::<ExportQualityLow>(F, Internal),
    Entry::typed::<LoudnessTargetUnreachable>(F, Internal),
    Entry::typed::<MediaFetchFailed>(F, Internal),
    // Open (Task 4c): it carries no details (every site sends `{}`), and the Effect generator
    // has no form for an empty closed object (`core-types/src/codegen/effect.ts` `object`).
    Entry::open(F, "PREVIEW_SESSION_CLOSED", Internal),
    Entry::typed::<SourceOutOfRange>(F, Internal),
    Entry::typed::<UnsupportedPixelFormat>(F, Internal),
    // Open (Task 4c): it carries no details (every site sends `{}`), and the Effect generator
    // has no form for an empty closed object (`core-types/src/codegen/effect.ts` `object`).
    Entry::open(F, "WORKER_PROTOCOL", Internal),
];

/// `FONT_MISSING`: a pinned font file that is not on this server, so captions using it are
/// unmeasured (`fin-node` `fonts::status`'s warning, and the server's font URLs' error).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FontMissing {
    /// The face key.
    pub key: String,
    /// The pinned file's SHA-256.
    pub sha256: String,
    /// Why it is missing.
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for FontMissing {
    const CODE: &'static str = "FONT_MISSING";
}

/// `ASSET_ROOT_UNMAPPED` (arch D40): an asset location whose root (a library or linked folder,
/// by id) has no folder on this server: offline here until it is mapped or relinked.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AssetRootUnmapped {
    /// The asset, when one is named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    /// The location's root as the record holds it (`fin_core`'s `AssetRoot`).
    pub root: serde_json::Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for AssetRootUnmapped {
    const CODE: &'static str = "ASSET_ROOT_UNMAPPED";
}

/// `ASSET_HASH_MISSING` (arch D40): assets whose whole-file hash is not recorded yet.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AssetHashMissing {
    /// The assets without a hash.
    pub assets: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for AssetHashMissing {
    const CODE: &'static str = "ASSET_HASH_MISSING";
}

/// `PREVIEW_STALLED` (6F Global Constraints, Decision 14): the browser preview's video or audio
/// could not keep up (the audio rings ran dry, more read cursors than span slots, a source still
/// being made or unreadable). A notice the engine raises, never thrown: the scheduler holds video
/// rather than play silence silently.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PreviewStalled {
    /// `video` or `audio`.
    pub what: String,
    /// The asset, when one is to blame.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    /// How long it stalled, in milliseconds (0 when not measured).
    pub millis: f64,
    /// Why: audio's `underrun`, `cursors`, `making`, `source` or `read`; video's `decoders`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The item that is silent (`cursors`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    /// The job making the asset's audio (`making`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    /// The code of the failure behind it (`source`, `read`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
}

impl Details for PreviewStalled {
    const CODE: &'static str = "PREVIEW_STALLED";
}

/// `PREVIEW_UNSUPPORTED` (6F Global Constraints, Decision 23): the browser preview engine refuses
/// to mount on a page without every API it needs; the fix names the fallback player
/// (server-rendered scrub frames and the `540` proxy in a `<video>` element).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PreviewUnsupported {
    /// What is missing, in this order: `webgpu`, `webcodecs`, `crossOriginIsolated`,
    /// `audioWorklet`, `offscreenCanvas`.
    pub missing: Vec<String>,
}

impl Details for PreviewUnsupported {
    const CODE: &'static str = "PREVIEW_UNSUPPORTED";
}

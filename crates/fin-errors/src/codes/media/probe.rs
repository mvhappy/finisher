//! The details of the media feature's probe and read codes (#323 Task 4c): what a file is, how
//! it is read, and the caches and mapped files that hold what was read.
//!
//! The decoders' and demuxers' refusals travel far, and each hop may add keys. `fin-probe` names
//! the file as `path` (`with_path`); `finisherd` names a probe's file by the caller's `path`, an
//! export check's as `file` (`probe-worker.ts`), and for a consumer of an asset drops `path` and
//! `mount` and names the `asset` (`scrubPath`); a frame feed's failure names its `job`
//! (`frames.ts`), as a worker probe's memory end does. In a worker, `fin-workers`' `job_error`
//! moves the `fix` into `details`, and a source a layer cannot read is that layer's skip with
//! the source's `asset` and the error's `message` added; an export's render fails on a frame's
//! first refusing skip with that skip's details plus `at` (the timeline time), `frame` and
//! `items` ([`SkipOfFrame`], `render_video.rs` `refusal`). A media job's commit names a file it
//! refuses relative to the job (`media.render.ts`, `media.look.ts`: `file`). An export's
//! preflight lists every refusal and warning beside the first (`render.ts` `refusalError`:
//! `refusals`, `warnings`, whole errors). So a decoder's code has every field optional: one of
//! those hops, or a bare `CoreError::new`, leaves any of them out.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{ExportTemplatePick, SkipOfFrame};
use crate::Details;

/// `UNSUPPORTED_CONTAINER` (spec §17): a file this build does not read. `fin-container` names the
/// `format` and the `reason` (`contentEncoding`, or the refusal's text, which `fin-probe` copies
/// from the message when the container gave none); `fin-probe` names a file no reader takes
/// (`reason`, `path`); the image decoder a file that is no image (`kind: image`); the browser
/// preview a proxy that is not one plain MP4 (`container`, `fragmented`). Relayed as the module
/// docs say.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct UnsupportedContainer {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub container: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fragmented: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<SkipOfFrame>>,
}

impl Details for UnsupportedContainer {
    const CODE: &'static str = "UNSUPPORTED_CONTAINER";
}

/// `UNSUPPORTED_TRANSFORM` (sub-project 6 spec §17): an MP4 track `matrix` that is not a rotation
/// by a multiple of 90° (its nine fixed-point values), or a Matroska video track with a 360°
/// projection or a pose (`projectionType`). Relayed as the module docs say.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct UnsupportedTransform {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matrix: Option<Vec<i64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projection_type: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<SkipOfFrame>>,
}

impl Details for UnsupportedTransform {
    const CODE: &'static str = "UNSUPPORTED_TRANSFORM";
}

/// The tile group an AV1 bitstream check refused (`MEDIA_CORRUPT {check: tileOrder}`): its first
/// and last tile, the tile expected next and the picture's tile count.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TileSpan {
    pub start: u64,
    pub end: u64,
    pub expected: u64,
    pub total: u64,
}

/// `MEDIA_CORRUPT` (spec §17): a structurally broken file, stream or cache file. `at` locates the
/// fault: a byte offset (`fin-container`, with the `box` type; the Ogg and WAVE readers), a
/// sample time (the audio sources' `pts`), a named place (`header`, `end`, `esds`, `edts`, `moov`,
/// a cache file such as `index.bin`, `table.bin` or a frame feed's chunk) or, on an export's
/// render failure, the timeline time; so any JSON. The video bitstream guard names the `check`
/// (`reason: bitstream`, with the `parser`'s words, sizes, a reference `slot` or the `tiles`);
/// the audio readers the `format`, `backend`, `during` and the counts that disagree; the image
/// decoders `format` and `reason`; `fin-probe` a sample table larger than its file (`value`,
/// `size`). Some sites send `{}`. Relayed as the module docs say.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct MediaCorrupt {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#box: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parser: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codec: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub during: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hresult: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chunk: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_chunks: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priming: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub padding: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub samples: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frames: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub declared: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sequence: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub granule: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pts: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timescale: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_width: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_height: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ref_width: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ref_height: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tiles: Option<TileSpan>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    /// The frame an export's render failed on, or the packet a Media Foundation check refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<SkipOfFrame>>,
}

impl Details for MediaCorrupt {
    const CODE: &'static str = "MEDIA_CORRUPT";
}

/// `MEDIA_LIMIT` (spec §17): past one of Finisher's limits, named by `limit` (`fin-container`'s
/// `maxSamples` and the others, with `value` and `max`; `imagePixels`, `svgBytes`, `lottieBytes`,
/// `captionRaster`, `captionInput` (the render worker's caption input caps: `what`, `value`, `max`,
/// one caption's `item`), `surfaces`, `gpuMemory`, `gpuTexture` (with `max`), `groupMemory`, `matteBytes`, `maxSeconds`, `rate`,
/// `memory` …), with that limit's own numbers (a caption raster's are fractions). A probe under
/// the in-process sample limit is marked for a worker probe (`inProcessLimit`, the file's
/// `fingerprint` and `size`); a worker probe or export check that ran out of memory names its
/// `job` and that end's code as `cause`; the table-memory preflight the bytes `needed` and
/// `allowed`. Relayed as the module docs say (a compositor skip of a quad names its `quad`).
/// The mask list's (arch D47): `masks` (a layer's list past 16 entries, its `count`) and
/// `matteTracks` (a frame past 4 track matte composites; the preflight's peak `count`), the
/// preflight's grouped as a layer verdict (the first's `item`, every entry as `items`, the
/// report as an export's first refusal); a matte track's layer reported on the layer it masks
/// names that layer's `mask`, the `track`, the `source` layer and `via`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct MediaLimit {
    pub limit: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_drawn: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_mask: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via: Option<Vec<super::MatteVia>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub what: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_pixels: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_side: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needed: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_process_limit: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quad: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<super::ExportSkipRow>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refusals: Option<Vec<super::ReportError>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warnings: Option<Vec<super::ReportError>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picked: Option<ExportTemplatePick>,
}

impl Details for MediaLimit {
    const CODE: &'static str = "MEDIA_LIMIT";
}

/// `CODEC_UNAVAILABLE` (spec §17): no decoder or encoder here for a stream, or a policy refuses
/// one. The registry names the `codec`, `direction` and `os`; a backend adds itself (`backend`)
/// and why (`reason`: `channels`, `rate`, `bitrate`, `profile`, `bitDepth`, `chroma`, `size`,
/// `refScaling`, `session`, `dolbyVisionProfile5`, a policy's `gpuForDistributed` with its
/// `purpose` and vendor `class` …) with the stream's own facts, the OS codecs their `status` or
/// `hresult`. `profile` is VP9's or AV1's number, or AAC's (`he-aac`) or a DXVA profile's name;
/// `guidance` is a guidance row's code from `fin-codecs` (`mediaFeaturePack`) and the caps
/// report's rows (`{code, batch?, fix}`) from `finisherd`'s proxies: so both any JSON. The
/// browser preview names the `fourcc` it does not decode (`where: client`); `asset.reprobe
/// --deep` the `asset` and the deep probe's `failure` (a whole error, or null); an export's
/// preflight the first `asset` and every source as `assets` beside its other `refusals` and
/// `warnings`. Some sites send `{}`. Relayed as the module docs say.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CodecUnavailable {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codec: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub os: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purpose: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guidance: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hresult: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub during: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object_type: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bit_depth: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monochrome: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shift: Option<Vec<u64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ref_width: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ref_height: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channels: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_configuration: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_layout: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bitrate: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applied: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fourcc: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#where: Option<String>,
    /// The browser preview names the proxy `tier` and the frame `index` too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assets: Option<Vec<UndecodedSource>>,
    /// The preflight's refusals and warnings: whole errors, any code's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refusals: Option<Vec<super::ReportError>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warnings: Option<Vec<super::ReportError>>,
    /// `fin render --check`'s lines for every refusal and warning (`commands/render.rs` `checked`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<Vec<String>>,
    /// The template `fin render --check` picked (`commands/render.rs` `checked`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picked: Option<ExportTemplatePick>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    /// The worker's fix (`job_error`), or the Linux AAC decoder's `codecPlugin`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<SkipOfFrame>>,
}

impl Details for CodecUnavailable {
    const CODE: &'static str = "CODEC_UNAVAILABLE";
}

/// A source track nothing here decodes, in an export's preflight (`CODEC_UNAVAILABLE.assets`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct UndecodedSource {
    pub asset: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codec: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<String>,
    /// `probe`: the original's shallow probe failed (the preflight's `codecs`), with its code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probe_error: Option<String>,
}

//! The details of the media feature's export codes (#323 Task 4c): what the export preflight
//! refuses or warns, what a render job's frame or mix refuses, the encode's quality warnings and
//! the templates and revs an export cannot use.
//!
//! Two relays reach every code the preflight refuses (`fin_media::export::preflight`):
//! finisherd's `refusalError` (`media/render.ts`) keeps the first refusal's details and adds
//! `refusals` and `warnings` (the whole report); `fin render --check` (`commands/render.rs`
//! `checked`) sends the first refusal's code with `refusals`, `warnings`, `lines` and `picked`
//! only, so every field of those codes is optional. A render job's frame refusal
//! (`fin-workers` `render_video.rs` `refusal`) is the first refusing skip's own details with
//! `at`, `frame` and `items` (every refusing skip of the frame, [`super::ExportSkipRow`]).
//!
//! `ENCODE_FAILED` stays open: every encoder backend (fin-codecs on three OSes) and the export's
//! verification raise it with keys of their own that disagree in type (`cause` a code string in
//! `proxy_audio.rs`, an error's details object in `render.rs` and `render_verify.rs`; `video` and
//! `audio` booleans for `tracks`, strings or null for `editList`; `got`/`want` any JSON).
//! Its `reason: level` (6E Task 33, the judge's ruling of 2026-11-28: an export never signals a
//! level its stream violates) is raised by VideoToolbox's session for a level it cannot signal
//! (`level`: the level, or null) and by the export's mux for any H.264 export whose measured
//! stream breaks the level its record signals (`fin_codecs::fit::Measure`, at the access unit
//! that breaks it: the export stops there): `level` the level signalled, `fits` the smallest
//! level that admits the stream up to there (null past 6.2), `limit` `hrd` (its reference
//! decoder) or `minCr` (an access unit past its compression ratio), `accessUnit` where,
//! `worstSecondBits` its worst second up to there, `measuredAccessUnits` how many access units
//! were measured (the message says "measured up to access unit N"); the fix offers `av1-web`. A record the check cannot hold
//! the stream to fails before a sample with no `fits`: `limit` `fields` (its SPS may code
//! fields) or `record` (too short, no SPS it can read, or a level Table A-1 lacks; `level` null
//! when the record names none). Failing is the interim until the owner decides whether such a
//! stream is re-signalled at `fits` instead.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Details;

/// One of an export report's refusals or warnings, a whole error: `{code, message, details,
/// fix?, class?}` (each its own code's details; `class`, the server's wire stamp, #323 Task 3b,
/// reaches a refusal, never a `warnings` entry, and is optional for both).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReportError {
    pub code: String,
    pub message: String,
    #[serde(default)]
    pub details: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
}

/// An export's destination as reports name it (`fin_media::jobs::ExportFile`): a file name
/// when `external`, else the project-relative `path`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ExportFileRef {
    pub external: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// A volume without room for the export (`destination` or `serverData`): its `free` bytes and
/// the bytes `needed`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ExportSpaceShort {
    pub volume: String,
    pub free: u64,
    pub needed: u64,
}

/// The template a render without one took (finisherd's `TemplatePick`): `template`, the aspect's
/// `wanted` one, `reason` (`aspect`, `unsupported`), `aspect` (`9:16`, `other`) and `why`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ExportTemplatePick {
    pub template: String,
    pub wanted: String,
    pub reason: String,
    pub aspect: String,
    pub why: String,
}

/// `EXPORT_DESTINATION`: a look's or an export's destination it may not write. The preflight
/// names every problem (`reasons`; `reason` the first: `exists`, `protected`, `notWritable`,
/// `name`, `space` with the `space` rows) and the `file`; the commit (`media.render.ts`) one
/// `reason` and the `file`; a look's frames folder `dir` with the guard's `reason` (or an errno),
/// or `reason: framesWithheld` with the agent's `session` or the unverified peer's `cause`.
/// `file` and `dir` are locations a plugin caller does not see (`plugins/scrub.ts`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ExportDestination {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasons: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<ExportFileRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub space: Option<Vec<ExportSpaceShort>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
    /// The preflight's refusals, whole errors (each its own code's details; the wire's `class`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refusals: Option<Vec<ReportError>>,
    /// The preflight's warnings, whole errors.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warnings: Option<Vec<ReportError>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picked: Option<ExportTemplatePick>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for ExportDestination {
    const CODE: &'static str = "EXPORT_DESTINATION";
}

/// One original an export cannot read: `asset`, `reason` (`missing`, `link`, `cloudOnly`,
/// `escapes`, `changed`, `io`, `unmapped`, `notInManifest`, an opener's reason) and, in the
/// preflight, `proxy: true` when a proxy of it exists (never used in its place).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ExportMissingOriginal {
    pub asset: String,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy: Option<bool>,
}

/// `ORIGINALS_MISSING`: an original cannot be read. A job or RPC names one `asset` and its
/// `reason` (`root`, `null` or the location's root, for `unmapped`; a worker's opener adds its
/// `message`, and `fix` for `changed`); an export lists them in `assets` (preflight, prepare, a
/// mix); a listen's mix sends `reason` alone; a render frame's refusal adds `at`, `frame`,
/// `items`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct OriginalsMissing {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// An unmapped original's root as the record holds it (`fin_core`'s `AssetRoot`, as
    /// `ASSET_ROOT_UNMAPPED.root`), or null.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assets: Option<Vec<ExportMissingOriginal>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<super::ExportSkipRow>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refusals: Option<Vec<ReportError>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warnings: Option<Vec<ReportError>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picked: Option<ExportTemplatePick>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
}

impl Details for OriginalsMissing {
    const CODE: &'static str = "ORIGINALS_MISSING";
}

/// A caption block the preflight found without a layout: its `item`, `reason` and font `keys`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ExportUnmeasuredCaption {
    pub item: String,
    pub reason: String,
    pub keys: Vec<String>,
}

/// An entry of `CAPTIONS_UNMEASURED`'s `items`: a caption item's id (the preflight, a skip) or,
/// in a render frame's refusal, a refusing skip.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ExportCaptionItem {
    Item(String),
    Skip(Box<super::ExportSkipRow>),
}

/// `CAPTIONS_UNMEASURED`: captions without a layout. The preflight lists the `items`, their font
/// `keys` and each block (`captions`); a caption's skip names its `reason` (`fontMissing`,
/// `fontFetchFailed`, `fontUnpinned`, `noMeasurer`; `null` when the plan says none), `keys` and
/// item; a render frame's refusal adds `at`, `frame` and its skip rows as `items`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CaptionsUnmeasured {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keys: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<ExportCaptionItem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub captions: Option<Vec<ExportUnmeasuredCaption>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refusals: Option<Vec<ReportError>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warnings: Option<Vec<ReportError>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picked: Option<ExportTemplatePick>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for CaptionsUnmeasured {
    const CODE: &'static str = "CAPTIONS_UNMEASURED";
}

/// `LUT_INVALID`: a LUT an effect cannot use, by `reason`: `missing` (with the opener's `open`
/// and `message` when it refused), `notALut`, `tooLarge` (`maxBytes`), `table`, `domain`, or a
/// `.cube` parse error at `line` (`keyword` for an unknown one). Raised as a skip; a render
/// frame's refusal adds `at`, `frame`, `items`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct LutInvalid {
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keyword: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<super::ExportSkipRow>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    /// As the export's first preflight refusal: the whole report (`media/render.ts`) and
    /// `fin render --check`'s lines and pick (`commands/render.rs` `checked`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refusals: Option<Vec<ReportError>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warnings: Option<Vec<ReportError>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picked: Option<ExportTemplatePick>,
}

impl Details for LutInvalid {
    const CODE: &'static str = "LUT_INVALID";
}

/// `LAYER_UNAVAILABLE`: a layer this build cannot draw. The preflight lists its verdicts as
/// `items` only. A skip names its `reason`: `notYet` (a pack transition's `transition` and
/// `transitionKind`), `noSource`, `svgUnchecked` (`asset`, `why`, `retryable`, the font
/// `families`, a refused face's `cause` code and `causeReason`); the preview's
/// `rasterWorkerCrashed` names the `layer`, its `cause` and `detail`. A matte track's layer
/// reported on the layer it masks (arch D47) names that layer's `mask`, the `track`, the
/// `source` layer (`sourceDrawn`, a mask of its own as `sourceMask`) and, through nested
/// tracks, `via`. A render frame's refusal adds `at`, `frame`, `items`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct LayerUnavailable {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<super::ExportSkipRow>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retryable: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub families: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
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
    pub at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refusals: Option<Vec<ReportError>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warnings: Option<Vec<ReportError>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picked: Option<ExportTemplatePick>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for LayerUnavailable {
    const CODE: &'static str = "LAYER_UNAVAILABLE";
}

/// `REV_UNAVAILABLE` (fin-store `project_at`): `branch` cannot be read at `rev` (its `head`
/// rev), `reason` `afterHead` or `folded`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RevUnavailable {
    pub branch: String,
    pub rev: u64,
    pub head: u64,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for RevUnavailable {
    const CODE: &'static str = "REV_UNAVAILABLE";
}

/// `FORMAT_TEMPLATE_INVALID` (fin-media `template::parse`): the field at JSON pointer `path`
/// (`""`: the document) fails `reason`; `shape` names the parser's `line` and `column`; the
/// `template`'s name when it has a usable one.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct FormatTemplateInvalid {
    pub path: String,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for FormatTemplateInvalid {
    const CODE: &'static str = "FORMAT_TEMPLATE_INVALID";
}

/// An audio effect the mixer skipped: the plan `item`, the `effect`'s id and its `kind`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ExportSkippedEffect {
    pub item: String,
    pub effect: String,
    pub kind: String,
}

/// `AUDIO_EFFECT_UNAVAILABLE` (an export's mix, `render_audio_skips.rs`): the effects of kinds
/// this build does not know, as `items`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AudioEffectUnavailable {
    pub items: Vec<ExportSkippedEffect>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for AudioEffectUnavailable {
    const CODE: &'static str = "AUDIO_EFFECT_UNAVAILABLE";
}

/// One problem of `EXPORT_TEMPLATE_UNSUPPORTED`: the `codec` (`direction: encode`) and why
/// (`reason`: `encoder`, `softwareOnly`, `notQualified`, `bitrate`, `size`, `level`, `codec`,
/// a policy's), with the template's `profile`, the `guidance` codes and their `batch`, the
/// `bitrate` past the encoders' and the highest H.264 `level` (`level_idc`) one signals.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ExportEncodeGap {
    pub codec: String,
    pub direction: String,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guidance: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bitrate: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<u64>,
}

/// `EXPORT_TEMPLATE_UNSUPPORTED`: no allowed encoder here produces the `template`, or its output
/// cannot be encoded. `reason` (`encoder`, `softwareOnly`, `size`, `level`, `codec`) and every
/// problem in `missing`; `offer: av1-web` when that template is the way out; a `size` out of
/// bounds or without an H.264 level (`bps`), the level it `needs` past what the `backends`
/// signal, the template's field `path` (a JSON pointer) for a codec no export produces.
/// finisherd adds `checking: true` while a hardware encoder's quality check runs.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ExportTemplateUnsupported {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing: Option<Vec<ExportEncodeGap>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[u32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bps: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub needs: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backends: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checking: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refusals: Option<Vec<ReportError>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warnings: Option<Vec<ReportError>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picked: Option<ExportTemplatePick>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for ExportTemplateUnsupported {
    const CODE: &'static str = "EXPORT_TEMPLATE_UNSUPPORTED";
}

/// Where the timeline's picture sits inside the template's frame (pixels).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ExportViewport {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// `EXPORT_ASPECT_FIT` (a warning, `fit::aspect_fit_warning`): the `timeline` (`[w, h]`) is
/// fitted into the `template`'s `frame` at `viewport`, on black bars.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ExportAspectFit {
    pub timeline: [u32; 2],
    pub frame: [u32; 2],
    pub template: String,
    pub viewport: ExportViewport,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for ExportAspectFit {
    const CODE: &'static str = "EXPORT_ASPECT_FIT";
}

/// `EXPORT_QUALITY_LOW` (a warning, `render_verify.rs`): `what: video`, a sampled `frame`
/// decoding below T5 (`psnr` in dB, absent or `null` for identical planes; `ssim`), or `what:
/// loudness`, the exported audio `lu` LU from the mix.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ExportQualityLow {
    pub what: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub psnr: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssim: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lu: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for ExportQualityLow {
    const CODE: &'static str = "EXPORT_QUALITY_LOW";
}

/// `LOUDNESS_TARGET_UNREACHABLE` (a warning, fin-audio `normalise`): the `target` LUFS cannot
/// be reached from the `measured` loudness (`null`: silent).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct LoudnessTargetUnreachable {
    #[serde(default)]
    pub measured: Option<f64>,
    pub target: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for LoudnessTargetUnreachable {
    const CODE: &'static str = "LOUDNESS_TARGET_UNREACHABLE";
}

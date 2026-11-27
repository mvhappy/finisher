//! The details of the media feature's SVG, template, font and matte check codes (#323 Task 4c).
//!
//! `media.svgCheck` and `media.templateCheck` run in throwaway workers. The worker's own refusal
//! (`{reason}`, plus the `fix` fin-workers' `job_error` moves into `details`) is the job row's
//! error; `finisherd` maps how the job ended to a verdict (`svg-check-verdict.ts`,
//! `template-check.ts`), adding the `fingerprint`, and for a crash, hang or memory end the `job`
//! and that end's code as `cause`. A look skips a layer with the same code and the refusal's own
//! details; an export's render fails on a frame's first refusing skip (`render_video.rs`
//! `refusal`) with that skip's details plus `at`, `frame` and `items` ([`SkipOfFrame`]).
//! `TEMPLATE_INVALID` and `MATTE_MISSING` are also layer verdicts an export's preflight groups
//! (`export/preflight/items.rs`): the first entry's details and every entry as `items`, so their
//! `items` are [`ExportSkipRow`]s, which a frame's skip fits too.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Details;

/// One refusing skip of the frame an export's render failed on (the failure's `items`): the
/// item, its kind, the skip's code and that code's own details (any code's: any JSON object).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SkipOfFrame {
    pub item: String,
    pub kind: String,
    pub code: String,
    pub details: Value,
}

/// One row of a refusal's `items`: a render frame's refusing skip (`{item, kind, code,
/// details}`, `details` the skip's own, any code's, so any JSON) or a preflight layer verdict
/// (`{code, item?, asset?}` with the verdict's details flattened: `reason`, `kind`, a
/// transition's `transition` and `transitionKind`, and a matte track's layer reported on its
/// reader, arch D47: the reader's `mask`, the `track`, the `source` layer and `via`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ExportSkipRow {
    pub code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via: Option<Vec<MatteVia>>,
}

/// A link of a nested track matte's issue (arch D47, the compositor's `source/mattes.rs`
/// `note`, outermost first): the `track` read, the `source` layer on it whose own mask (`mask`;
/// null when the link had none) read the next track.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct MatteVia {
    pub track: String,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask: Option<String>,
}

/// `SVG_UNSAFE` (6D Decision 13): the pre-pass or the conversion refused the SVG (`reason`, the
/// refusal's text cut to 200 characters, with the worker's `fix`), or `media.svgCheck` ran out
/// of memory (`reason: memory`, with the `job` and its end's code as `cause`); `finisherd` adds
/// the `fingerprint` checked. A look's skip carries the `reason` only; an export's render
/// failure adds `at`, `frame` and `items`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SvgUnsafe {
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<SkipOfFrame>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
}

impl Details for SvgUnsafe {
    const CODE: &'static str = "SVG_UNSAFE";
}

/// `SVG_INVALID` (6D Decision 13): the SVG does not parse or convert, is not UTF-8 or has no
/// size in px (`reason`, the text cut to 200 characters, with the worker's `fix` where it gave
/// one), or `media.svgCheck` crashed or hung on it (`reason: crashed|hung`, with the `job` and
/// its end's code as `cause`); `finisherd` adds the `fingerprint` checked. A look's skip carries
/// the `reason` only; an export's render failure adds `at`, `frame` and `items`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SvgInvalid {
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<SkipOfFrame>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
}

impl Details for SvgInvalid {
    const CODE: &'static str = "SVG_INVALID";
}

/// `SVG_UNCHECKED` (6D Task 14): the SVG of `fingerprint` has no verdict, `reason`: how its check
/// ended (`workerUnavailable`, `cancelled`, `timeout`, `failed`, `interrupted`, `changed`) or
/// `backedOff`; `cause` is the code the check ended with, when it recorded one.
/// `asset.svgVerdict` adds `retryable: true` and `retryAfterMs`, the time left before it checks
/// again.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SvgUnchecked {
    pub fingerprint: String,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retryable: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for SvgUnchecked {
    const CODE: &'static str = "SVG_UNCHECKED";
}

/// `TEMPLATE_INVALID` (6D Decisions 17 and 27): thorvg or the reader refused the Lottie template
/// (`reason`: `loadFailed` with thorvg's `result` code or the reader's `why`; `slots` with the
/// `result` and, from `media.templateCheck`, the `slot` refused alone; `renderFailed`), or its
/// check crashed, hung or ran out of memory (`reason: crashed|hung|memory`, with the `job` and
/// its end's code as `cause`). A sized check, and a look past a kept refusal of that size class,
/// name the class as `side`. The worker's `fix` rides in the job row's details. `finisherd` adds
/// the `fingerprint` checked and, at commit (the template gate), the `asset`; a look's skip of a
/// refused size class names both. An export's render failure adds `at`, `frame` and `items`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TemplateInvalid {
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fingerprint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<ExportSkipRow>>,
    /// As the export's first preflight refusal: the whole report (`media/render.ts`) and
    /// `fin render --check`'s lines and pick (`commands/render.rs` `checked`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refusals: Option<Vec<super::ReportError>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warnings: Option<Vec<super::ReportError>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picked: Option<super::ExportTemplatePick>,
}

impl Details for TemplateInvalid {
    const CODE: &'static str = "TEMPLATE_INVALID";
}

/// `TEMPLATE_UNCHECKED` (6D Decision 27): the template of `fingerprint` has no verdict. At
/// `asset.probe` and at commit (which names the `asset`), `reason` is how its check ended
/// (`workerUnavailable`, `cancelled`, `timeout`, `failed`, `interrupted`), with that end's code
/// as `cause`. A look's skip names the `asset` and whether it is `retryable`, with `reason:
/// noVerdict|otherBytes`, or `reason: sizeUnchecked` and the size class `side`. An export's
/// render failure adds `at`, `frame` and `items`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TemplateUnchecked {
    pub fingerprint: String,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retryable: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<SkipOfFrame>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for TemplateUnchecked {
    const CODE: &'static str = "TEMPLATE_UNCHECKED";
}

/// One of `FONT_UNPINNED.items`: a caption id (the status warning) or a refusing skip (an
/// export's render failure).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum FontUnpinnedItem {
    Caption(String),
    Skip(SkipOfFrame),
}

/// `FONT_UNPINNED` (4C Decision 35), an error and a warning: text needs fonts no pin of the
/// project provides. `asset.probe` refuses an SVG naming unpinned `families`; a look skips the
/// text of an SVG (`asset`, `families`) or a Lottie template (`families`), and an export's render
/// fails on that skip (`at`, `frame`, `items`). The project status warns of a face `key`
/// (`family|weight|slope` or `script:<code>`) that caption `items` need. `items` is the caption
/// ids in the warning and [`SkipOfFrame`] objects in the render failure ([`FontUnpinnedItem`]).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct FontUnpinned {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub families: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<FontUnpinnedItem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for FontUnpinned {
    const CODE: &'static str = "FONT_UNPINNED";
}

/// `MATTE_PRODUCER_UNAVAILABLE` (6D Task 17): `media.matte.encode` of the video asset `source`
/// on a server with no matte producer.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct MatteProducerUnavailable {
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Details for MatteProducerUnavailable {
    const CODE: &'static str = "MATTE_PRODUCER_UNAVAILABLE";
}

/// `MATTE_MISSING` (6D Decision 2): the `matte` of `item`'s mask (which the compositor names
/// again as `mask`) gives no frame, `reason`: `notAMatte`, `missing`, `noVideo`, `open` (the
/// reader's refusal: its code as `open`, its details, any code's, as `openDetails`), `decode`
/// (the decoder's code and `message`) or `format` (a decoded pixel `format` without luma). A
/// look draws the layer unmasked; an export's render fails (`at`, `frame`, `items`). The
/// preflight names a list entry's matte the project lacks (`notAMatte`) or cannot read
/// (`missing`). A matte track's layer reported on the layer it masks (arch D47) adds that
/// layer's `mask`'s `track`, the `source` layer (`sourceDrawn`, its own entry as `sourceMask`)
/// and `via` (the compositor's note, `source/mattes.rs`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct MatteMissing {
    pub item: String,
    pub matte: String,
    pub reason: String,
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
    pub via: Option<Vec<MatteVia>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_details: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<ExportSkipRow>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    /// As the export's first preflight refusal: the whole report (`media/render.ts`) and
    /// `fin render --check`'s lines and pick (`commands/render.rs` `checked`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refusals: Option<Vec<super::ReportError>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warnings: Option<Vec<super::ReportError>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picked: Option<super::ExportTemplatePick>,
}

impl Details for MatteMissing {
    const CODE: &'static str = "MATTE_MISSING";
}

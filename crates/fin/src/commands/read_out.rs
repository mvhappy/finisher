//! The `read` group's answers (arch D54 outputs, #325 Task 4a): `look`, `listen`, `render`
//! and `view` (`status` is [`super::view::StatusOutput`]). The parts a worker or the server
//! makes are their values as sent (`fin-media`'s `LookResult`, `ListenResult` and
//! `ExportReport`, the server's job view), named in each field's documentation, typed by
//! their mirrors (`media_wire_out`, `media_result_out`; #740; `fin` does not depend on
//! `fin-media`), with the keys #771 renamed as the answers name them.

use fin_core::Rational;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::commands::media_wire_out::results as M;

/// `fin look`: the stills drawn, or (`--no-wait`) the job drawing them; `timeline` and `times`
/// (`--at`) as resolved; `kind` says which (#571). A `job` is the job's id in every answer.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum LookOutput {
    Drawn(Box<LookDrawn>),
    Queued(LookQueued),
}

/// `media.look`'s result (`fin-media`'s `LookResult`, its `frames` as `stills`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LookDrawn {
    pub timeline: String,
    pub times: Vec<Rational>,
    /// The branch head the stills were drawn at: the one the job read when it ran, which may be
    /// past the head `fin` resolved `times` against (#688). A server before #688 names none:
    /// then it is the head `fin` read, which the stills are of or come after, and no read is
    /// marked.
    pub rev: u64,
    /// In `times` order: each frame's file, size, plan digest and source.
    pub stills: Vec<M::LookFrame>,
    /// The layers left out, and why.
    pub skipped: Vec<M::LookSkipped>,
    /// The GPU adapter that drew them.
    pub adapter: M::GpuAdapter,
    pub stats: M::LookStats,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LookQueued {
    pub timeline: String,
    pub times: Vec<Rational>,
    /// The branch head read as the job was submitted (#688): the job draws the head it reads
    /// when it runs, this one or a later one, which its result names. A server before #688
    /// names none: then it is the head `fin` read.
    pub rev: u64,
    /// The job's id.
    pub job: String,
}

/// `fin listen`: a line per measurement, the whole result (`--json`), or (`--no-wait`) the
/// job measuring; `kind` says which (#571).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum ListenOutput {
    Lines(ListenLines),
    Result(Box<ListenResult>),
    Queued(ListenQueued),
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListenLines {
    pub timeline: String,
    /// The branch rev measured: the head the job read when it ran (#688).
    pub rev: u64,
    pub from: Rational,
    pub to: Rational,
    /// The mix, each track and each note, one line each.
    pub lines: Vec<String>,
}

/// `media.listen`'s result (`fin-media`'s `ListenResult`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListenResult {
    pub timeline: String,
    /// The branch rev measured.
    pub rev: u64,
    pub from: Rational,
    pub to: Rational,
    pub mix: M::ListenStats,
    pub tracks: Vec<M::ListenTrack>,
    pub notes: Vec<M::ListenNote>,
    pub stats: M::ListenJobStats,
}

/// `from` and `to` when given.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListenQueued {
    pub timeline: String,
    /// The branch head read as the job was submitted (#688): the job measures the head it reads
    /// when it runs, this one or a later one, which its result names. A server before #688
    /// names none: then it is the head `fin` read.
    pub rev: u64,
    /// The job's id.
    pub job: String,
    #[serde(default)]
    pub from: Option<Rational>,
    #[serde(default)]
    pub to: Option<Rational>,
}

/// `fin render`: the templates (`--list-templates`), the preflight (`--check`, `--dry-run`),
/// the job (`--no-wait`, or a principal that cannot follow it), the file and its lines, or the
/// whole report (`--json`). `picked`: the template chosen when none was named. `kind` says
/// which; `job` is the job's id in every answer (#571 items 4 and 31).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum RenderOutput {
    Templates(RenderTemplates),
    Checked(RenderChecked),
    Queued(RenderQueued),
    Unfollowed(RenderUnfollowed),
    Done(RenderDone),
    Report(Box<RenderReport>),
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RenderTemplates {
    pub templates: Vec<Template>,
    pub lines: Vec<String>,
}

/// A format template (`media.templates`): its version and codecs; `note` says why it is not
/// supported here, `unsupported` is the refusal.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Template {
    /// The qualified id `@pub/pack:name`.
    pub name: String,
    /// The bare name that reaches it (fc §4.4 step 5), when one does.
    #[serde(default)]
    pub alias: Option<String>,
    pub title: String,
    pub template_version: u32,
    pub video_codec: String,
    pub audio_codec: String,
    #[serde(default)]
    pub pack: Option<TemplatePack>,
    pub supported: bool,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub unsupported: Option<fin_core::CoreError>,
}

/// The content pack serving a template.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TemplatePack {
    pub id: String,
    pub version: String,
}

/// The preflight (`{refusals, warnings}`, none refused) and its lines.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RenderChecked {
    pub preflight: crate::commands::media_wire_out::PreflightReport,
    pub lines: Vec<String>,
    #[serde(default)]
    pub picked: Option<Picked>,
}

/// `next`: the command that follows the job.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RenderQueued {
    /// The job's id.
    pub job: String,
    pub next: String,
    #[serde(default)]
    pub picked: Option<Picked>,
}

/// The job runs on; this principal cannot follow it (it needs `jobs.read`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RenderUnfollowed {
    /// The job's id.
    pub job: String,
    pub notice: String,
    pub next: String,
}

/// The export written: the job's id, the file and the report's lines.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RenderDone {
    pub job: String,
    /// The report's `file` (`fin-media`'s `ExportFile`).
    pub file: crate::commands::media_wire_out::ExportFile,
    pub lines: Vec<String>,
    #[serde(default)]
    pub picked: Option<Picked>,
}

/// The template a render picked, and why.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Picked {
    pub template: String,
    #[serde(default)]
    pub wanted: Option<String>,
    #[serde(default)]
    pub aspect: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
    pub why: String,
}

/// The export report (`fin-media`'s `ExportReport`, spec §9.3), as the worker made it.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RenderReport {
    pub file: crate::commands::media_wire_out::ExportFile,
    pub bytes: u64,
    pub blake3: String,
    pub duration: Rational,
    pub frames: u64,
    pub rate: Rational,
    /// The encoded frame (the report's `size`; #571: `size` counts bytes elsewhere).
    pub dimensions: crate::commands::item::out::Size,
    pub range: crate::commands::media_wire_out::ReportRange,
    /// The template used (the report's `template`; #571: `template` is a name elsewhere).
    pub template_ref: crate::commands::media_wire_out::TemplateRef,
    pub purpose: String,
    pub video: crate::commands::media_wire_out::ReportVideo,
    pub audio: crate::commands::media_wire_out::ReportAudio,
    pub av_offset_samples: f64,
    pub fell_back: Vec<crate::commands::media_wire_out::FellBack>,
    pub verify: crate::commands::media_wire_out::ReportVerify,
    pub digests: crate::commands::media_wire_out::ReportDigests,
    /// `fin_core`'s errors as warnings: the one warning shape (#571).
    pub warnings: Vec<crate::registry_output::Warning>,
    pub render_version: u32,
    pub audio_version: u32,
    #[serde(default)]
    pub text_engine: Option<String>,
    pub plan_samples: Vec<crate::commands::media_wire_out::PlanSample>,
    pub rev: u64,
    pub branch: String,
}

/// `fin view`: the screenplay lines that fit the budget, what was left out (`elided`) and
/// the token counts; `resolved` echoes the flags given.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ViewOutput {
    pub rev: u64,
    /// `--timeline` as given (`null`: every timeline).
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub timeline: Option<String>,
    pub lines: Vec<String>,
    pub elided: Vec<Elided>,
    pub line_tokens: u64,
    /// `ceil(chars / 4)` of this document.
    pub response_tokens: u64,
    #[serde(default)]
    pub resolved: Option<ViewResolved>,
}

/// What a budget step left out: `itemsTotal` lines (`detail`, `text`, `merge`, …), or a timeline's
/// `tail` from `offset`, with `next` (the `fin view` that shows it) or, when none can,
/// `next: null` and `blocked`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Elided {
    pub step: String,
    pub items_total: u64,
    #[serde(default)]
    pub timeline: Option<String>,
    #[serde(default)]
    pub from: Option<Rational>,
    #[serde(default)]
    pub to: Option<Rational>,
    #[serde(default)]
    pub offset: Option<u64>,
    #[serde(default)]
    pub header: Option<bool>,
    #[serde(default)]
    pub next: Option<String>,
    #[serde(default)]
    pub blocked: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ViewResolved {
    #[serde(default)]
    pub track: Option<String>,
    #[serde(default)]
    pub range: Option<ViewRange>,
    /// `--budget`: tokens (chars / 4).
    #[serde(default, rename = "tokenBudget")]
    pub token_budget: Option<u64>,
    #[serde(default)]
    pub detail: Option<bool>,
    #[serde(default)]
    pub full: Option<bool>,
    #[serde(default)]
    pub offset: Option<u64>,
}

/// `--range` resolved; an open end is `null`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ViewRange {
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub from: Option<Rational>,
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub to: Option<Rational>,
}

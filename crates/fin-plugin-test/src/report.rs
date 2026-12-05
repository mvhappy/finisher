//! What a profile run reports: per command what happened in each phase, every host call, and
//! the findings (each a failed check). `ok` is "no findings".

use serde::Serialize;
use serde_json::Value;

/// One failed check. `code` is the code the real host would answer or record for it
/// (`PLUGIN_TIMEOUT`, `PLUGIN_CRASHED`, `PLUGIN_PERMISSION_DENIED`, …) or, for a check the
/// host has no code for, the harness's own (`LOG_LEAK`, `ARGS_DELIVERED`, `HOOK_REPLY_INVALID`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    /// `answer`, `args`, `ops`, `cancel`, `permission`, `protocol`, `log` or `reply`.
    pub check: &'static str,
    pub code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// `hello`, `warm`, `cold` or `cancel`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phase: Option<&'static str>,
    pub message: String,
    #[serde(skip_serializing_if = "Value::is_null")]
    pub details: Value,
}

/// How one run of a command ended.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunSummary {
    /// `tx`, `data`, `reply` (a hook's), `error`, `timeout`, `crashed`, `protocol` or `skipped`.
    pub outcome: &'static str,
    /// The run's length. Kept for the checks, never in the report: a report is the same on
    /// every run of the same plugin and fixture.
    #[serde(skip)]
    pub ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ops: Option<usize>,
    /// The error code the job ended with.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// A cancel run: milliseconds from the cancel to the job's end (not in the report).
    #[serde(skip)]
    pub after_cancel_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandReport {
    pub name: String,
    pub timeout_s: u16,
    /// The sample arguments the runs used (made from the schema).
    pub args: Value,
    /// Arguments outside the schema were refused by the host and never sent.
    pub outside_args_refused: bool,
    /// Why the command was not run (no sample arguments pass its schema).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skipped: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warm: Option<RunSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cold: Option<RunSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cancel: Option<RunSummary>,
}

/// One declared hook handler (the `hook` profile).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HookReport {
    pub event: String,
    pub handler: String,
    pub timeout_s: u16,
    /// The sample request the runs sent.
    pub request: Value,
    /// What the warm run answered, when it was a valid reply (`allow`, `block`, `context`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warm: Option<RunSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cold: Option<RunSummary>,
}

/// One declared analyzer (the `analyzer` profile).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalyzerReport {
    pub id: String,
    /// The artifact kind it declares.
    pub artifact: String,
    /// Why it was not run.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skipped: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cold: Option<RunSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cancel: Option<RunSummary>,
    /// `progress` messages in the cold run.
    pub progress: usize,
    /// The cold run's longest stretch without one (from its start to its end; not in the
    /// report, a timing).
    #[serde(skip)]
    pub longest_gap_ms: Option<u64>,
}

/// One declared file command (the `file` profile).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileCommandReport {
    pub name: String,
    /// `import` or `export`.
    pub direction: &'static str,
    /// The sample arguments the runs used (made from the schema).
    pub args: Value,
    /// The sample input's name and type (an import's).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input: Option<String>,
    /// Why it was not run.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skipped: Option<String>,
    /// `tx` (an import's transaction, applied to the fixture) or `files` (an export's).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cold: Option<RunSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cancel: Option<RunSummary>,
    /// An export's files as the plugin declared them: name, media type and size.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<(String, String, u64)>,
}

/// One declared content definition checked by the `content` profile (8J Task 15, fc §7.3).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentReport {
    /// Contribution kind (`roles`, `prompts`, `skills`, `captionStyles`, `fontCatalogs`, `formatTemplates`).
    pub kind: &'static str,
    /// Qualified id (`@publisher/pack:<local>`).
    pub id: String,
    /// Package path of the definition file.
    pub file: String,
    /// Content SHA-256 (RFC 8785 canonical JSON for JSON definitions, raw bytes for skills).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
}

/// One declared UI surface checked by the `ui` profile (8K Task 13, fc §7.3).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiSurfaceReport {
    /// Surface kind (`statusItem`, `badge`, `toast`, `pane`, `card`, `inspector`, `railItem`,
    /// `handle`, `tool`, `overlay`, `clipOverlay`, `editor`, `panel`).
    pub kind: &'static str,
    /// The surface's id (or command name for a card).
    pub id: String,
    /// Whether the surface declares a `state` schema rendered via `plugin.ui` v1.
    pub stateful: bool,
    /// The filtered host context sent to `ui.render` (declared `dependsOn` paths only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<Value>,
    /// The valid state document returned by `ui.render` (for snapshot assertions).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<Value>,
    /// The valid state document as compact JSON text (`PluginUiRenderResult.documentJson`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub document_json: Option<String>,
    /// How the `ui.render` run ended, for a stateful surface on a code plugin.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub render: Option<RunSummary>,
}

/// Summary of a `ui` conformance profile run (8K Task 13, fc §7.3).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiReport {
    /// Contributed `ui.*` kinds in `ContributionKind::ALL` order.
    pub kinds: Vec<&'static str>,
    /// Declared surfaces and their `ui.render` outcomes.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub surfaces: Vec<UiSurfaceReport>,
    /// Declared theme names.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub themes: Vec<String>,
    /// Declared keymap names.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub keymaps: Vec<String>,
    /// Declared layout names.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub layouts: Vec<String>,
    /// Non-blocking accessibility lint warnings (e.g. `overlayUnlabelled`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<Value>,
}

/// A host call the plugin made, as the fake host answered it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CallRecord {
    pub command: String,
    pub phase: &'static str,
    pub method: String,
    /// The error code it was answered with, if refused.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// Made after the job's cancel (still answered, as the host answers it).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub after_cancel: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub ok: bool,
    pub profile: &'static str,
    /// `<id>@<version>`.
    pub plugin: String,
    pub runtime: &'static str,
    /// The fixture's source (`builtin` or `file`) and rev.
    pub fixture: Value,
    pub commands: Vec<CommandReport>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hooks: Vec<HookReport>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub analyzers: Vec<AnalyzerReport>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub file_commands: Vec<FileCommandReport>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub content: Vec<ContentReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ui: Option<UiReport>,
    pub calls: Vec<CallRecord>,
    pub findings: Vec<Finding>,
}

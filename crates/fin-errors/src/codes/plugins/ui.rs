//! The details of the UI contributions' codes (first-class spec §5, §9; plan 8K): what
//! `fin-plugin-api`'s validation of `contributes.ui` and the server's `plugin.ui.*` raise. The
//! validator's codes carry the relay keys of `plugins/manifest.rs` (`plugin`, `dir`, `problems`,
//! `errors`), each optional.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::ManifestProblem;
use crate::Details;

/// `UI_SPACE_UNKNOWN` (fc §5.12; 8K Task 3): a handle, tool or overlay names a coordinate space
/// outside the closed table (`canvas item source time itemTime track`), at JSON pointer `path`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct UiSpaceUnknown {
    pub space: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problems: Option<Vec<ManifestProblem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub errors: Option<Vec<ManifestProblem>>,
}

impl Details for UiSpaceUnknown {
    const CODE: &'static str = "UI_SPACE_UNKNOWN";
}

/// `UI_TOOL_GESTURE_UNSUPPORTED` (fc §5.12; 8K Task 3): a client that does not draw a tool's
/// gesture skips the tool and says so in `plugin.ui.contributions` (`fin-plugin-api`
/// `manifest::ui::tools::unsupported`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct UiToolGestureUnsupported {
    /// The tool's id.
    pub tool: String,
    /// The gesture (`point drag rect path range pick`).
    pub gesture: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
}

impl Details for UiToolGestureUnsupported {
    const CODE: &'static str = "UI_TOOL_GESTURE_UNSUPPORTED";
}

/// `UI_AGENT_PARITY` (fc §5.1 U7; 8K Task 6, Decision 4): a surface, tool, menu entry, card,
/// panel or keybinding (`surface`: its id, or its pointer under `contributes.ui` when it has
/// none) reaches `command`, which writes and which an agent cannot call; `path` is the JSON
/// pointer of the command's name. Refused at validation, for every source.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct UiAgentParity {
    pub surface: String,
    pub command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problems: Option<Vec<ManifestProblem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub errors: Option<Vec<ManifestProblem>>,
}

impl Details for UiAgentParity {
    const CODE: &'static str = "UI_AGENT_PARITY";
}

/// `UI_LABEL_MISSING` (fc §5.16; 8K Task 6): a button, tool, handle or rail item without a
/// `label` message key, at JSON pointer `path`; `surface` is the control's id, or the pane's or
/// card's that holds the button. Refused at validation (the accessibility lint).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct UiLabelMissing {
    pub surface: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problems: Option<Vec<ManifestProblem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub errors: Option<Vec<ManifestProblem>>,
}

impl Details for UiLabelMissing {
    const CODE: &'static str = "UI_LABEL_MISSING";
}

/// `UI_STATE_INVALID` (fc §5.4; 8K Task 8): the state document a `plugin.ui` render answered is
/// outside its surface's declared `state` schema, or over 64 KiB serialised (one problem, `path`
/// empty, `reason: size`). Nothing is cached or shown. The render's answer (people only) carries
/// every problem; the failed job's error, which any `jobs.read` caller sees, keeps each problem's
/// `reason` alone, its `path` and `message` empty (they name the document's keys and values).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct UiStateInvalid {
    /// The plugin's id.
    pub plugin: String,
    /// The surface's id.
    pub surface: String,
    pub problems: Vec<UiStateProblem>,
}

/// One way a state document misses its schema: where (an RFC 6901 pointer into the document),
/// why (the schema subset's reason) and a message; never the value itself.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct UiStateProblem {
    pub path: String,
    pub reason: String,
    pub message: String,
}

impl Details for UiStateInvalid {
    const CODE: &'static str = "UI_STATE_INVALID";
}

/// `UI_SURFACE_UNKNOWN` (fc §5.4; 8K Task 8, the first to raise it): a request names a surface
/// the plugin's installed version does not declare (a status item or pane, by `id`; for
/// `ui.notify` a toast). `reason: notRevealable` (8K Task 9, fc §5.15): a reveal, or the open of
/// one, names a surface that does not declare `revealable: true` (any more).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct UiSurfaceUnknown {
    /// The plugin's id.
    pub plugin: String,
    pub surface: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<UiSurfaceReason>,
}

/// Why a surface that exists is refused (`UI_SURFACE_UNKNOWN`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum UiSurfaceReason {
    NotRevealable,
}

impl Details for UiSurfaceUnknown {
    const CODE: &'static str = "UI_SURFACE_UNKNOWN";
}

/// `UI_RATE_LIMITED` (fc §6.4, §9; 8K Task 9): a plugin's `ui.state.set` passed 4 a second for one
/// surface, or its `ui.notify` and `ui.reveal` passed their shared budget (1 per 10 s, 6 a minute).
/// The call is dropped and counted; `retryAfterMs` says when one would be taken.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct UiRateLimited {
    /// The plugin's id.
    pub plugin: String,
    /// The host call (`ui.state.set`, `ui.notify`, `ui.reveal`) or RPC (`plugin.ui.reveal`).
    pub method: String,
    pub retry_after_ms: u64,
}

impl Details for UiRateLimited {
    const CODE: &'static str = "UI_RATE_LIMITED";
}

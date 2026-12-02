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

//! What `plugin.ui.contributions` answers (plan 8K Task 7; first-class spec §5.10, §6.4): the UI
//! contributions of the plugins a project offers, as data behind one digest. finisherd builds it
//! from the installed manifests (`apps/finisherd/src/plugins/ui/contributions.ts`) without
//! starting a plugin process; these are its types, generated to TypeScript.
//!
//! Each plugin's `ui` keeps its manifest's shape (`contributes.ui`, [`UiContributions`]) with what
//! the client cannot show taken out: a kind the client's handshake does not name (`kindUnsupported`),
//! a tool whose gesture it does not draw (`UI_TOOL_GESTURE_UNSUPPORTED {tool, gesture}`, fc §5.12),
//! and a layout's surface that is not served here (`surfaceAbsent`, fc §5.7). Each is listed in
//! `skipped`, so a client says what it left out rather than hiding it.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::UiContributions;
use super::spaces::Gesture;
use crate::contribution::ContributionKind;

/// `plugin.ui.contributions {projectId, branch?}`'s answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginUiContributions {
    /// BLAKE3 (hex) of the answer's canonical JSON without it: equal answers, equal digests.
    pub digest: String,
    /// The offered plugins with a UI contribution the client can show, by id.
    pub plugins: Vec<PluginUi>,
    /// What was left out for this client: the kinds and tools cut, plugin by plugin, then the
    /// layouts' docked surfaces.
    pub skipped: Vec<UiSkipped>,
}

/// One plugin's UI contributions as served.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginUi {
    /// `@<publisher>/<name>`.
    pub id: String,
    pub version: String,
    /// The `ui.*` kinds `ui` holds, in the kind table's order.
    pub kinds: Vec<ContributionKind>,
    /// The manifest's `contributes.ui`, less what was skipped.
    pub ui: UiContributions,
}

/// Why a surface was left out of the answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum UiSkipReason {
    /// The client's handshake does not name the kind (`kind`).
    #[serde(rename = "kindUnsupported")]
    KindUnsupported,
    /// The client does not draw the tool's gesture (`tool`, `gesture`; fc §5.12).
    #[serde(rename = "UI_TOOL_GESTURE_UNSUPPORTED")]
    ToolGestureUnsupported,
    /// A layout (`layout`) docks a surface that is not served here: its plugin is not offered in
    /// the project, has no such surface, or its kind was skipped for this client.
    #[serde(rename = "surfaceAbsent")]
    SurfaceAbsent,
}

/// One surface left out.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiSkipped {
    /// The plugin whose contribution was cut.
    pub plugin: String,
    /// What was left out: the kind (`ui.tools`), a tool or surface ref (`@pub/name:<id>`), or the
    /// reference a layout docks.
    pub surface: String,
    pub reason: UiSkipReason,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<ContributionKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gesture: Option<Gesture>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<String>,
}

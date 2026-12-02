//! `ui.tools` (first-class spec §5.12; plan 8K Task 3): a tool is a mode in the toolbar zone.
//! While it is active the host turns its gesture into geometry in the declared space; on release
//! it runs `commit.command`, one of the plugin's own, as the person, with the geometry bound to
//! the argument named after it ([`Gesture::geometry`]) and `commit.args` bound as a button's.
//! Ids and numbers only reach the command, so an agent gets the same effect by calling it with
//! the same arguments (U7). A tool is never the default tool (there is no key for it), the
//! escape chord always returns to the host's selection tool, and a tool shows its plugin's name
//! in its tooltip.
//!
//! `draft` is declarative: the plugin's own handles (by id) or a mark shape the host draws while
//! the gesture runs. A draft that calls the plugin mid-gesture (`call`) is reserved (fc §5.17,
//! U8) and refused.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::expr::Expr;
use super::marks::MarkShape;
use super::spaces::{Gesture, GestureOption, On};
use super::vocab::Bind;

/// What a `pick` gesture picks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PickTarget {
    Item,
    Asset,
    Track,
    Mark,
}

/// What the host draws while the gesture runs: a mark shape or the plugin's handles, exactly
/// one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Draft {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<MarkShape>,
    /// Ids of the plugin's `ui.handles`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handles: Option<Vec<String>>,
    /// Reserved (fc §5.17): a draft that calls the plugin. Parsed so it is refused by name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    pub call: Option<Value>,
}

/// The command a tool runs on release.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ToolCommit {
    /// One of the plugin's own commands.
    pub command: String,
    /// Arguments bound as a button's; never the geometry's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<BTreeMap<String, Bind>>,
}

/// A tool on the preview or the timeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Tool {
    pub id: String,
    /// A message key: the tool's name in the toolbar and its tooltip.
    pub title: String,
    /// A name from the host's icon set.
    pub icon: String,
    pub on: On,
    pub gesture: Gesture,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pick: Option<PickTarget>,
    /// A coordinate space by name (`spaces::SPACES`); an unknown one is `UI_SPACE_UNKNOWN`.
    pub space: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<Draft>,
    pub commit: ToolCommit,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<GestureOption>>,
    /// A name from the host's cursor set (sub-project 9's).
    pub cursor: String,
    /// A message key (§5.16's lint).
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<Expr>,
    /// A chord that activates the tool; its grammar and the reserved chords are 8K Task 5's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keybinding: Option<String>,
}

/// The tools a client that draws only `gestures` cannot offer, as `(tool id, gesture)`: it skips
/// each and says so in `plugin.ui.contributions` (`UI_TOOL_GESTURE_UNSUPPORTED {tool, gesture}`,
/// fc §5.12).
pub fn unsupported<'a>(tools: &'a [Tool], gestures: &[Gesture]) -> Vec<(&'a str, Gesture)> {
    tools
        .iter()
        .filter(|t| !gestures.contains(&t.gesture))
        .map(|t| (t.id.as_str(), t.gesture))
        .collect()
}

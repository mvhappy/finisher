//! A `plugin.ui` v1 job's params and result (first-class spec §5.4; plan 8K Task 8): `ui.render
//! {surface, context}` → `{state}`, the plugin's state document for one of its surfaces, and the
//! client RPC that asks for it (`plugin.ui.render`).
//!
//! The job is warm and interactive, never retried and never submittable by RPC (pl §3.4), and it
//! ends at [`UI_RENDER_TIMEOUT_S`]. Its `context` is the host context of fc §5.4, built by the
//! host ([`render_context`]): the surface's declared `dependsOn` paths, each a host-context path
//! (never a live source, fc §5.13), with `project.id` and `branch.id` the host's own. A render
//! has no `net.fetch` (`EGRESS_DENIED {reason: surfaceJob}`, fc §5.1 U7). The state it answers
//! is checked against the surface's `state` schema, at most
//! [`MAX_STATE_BYTES`](crate::manifest::ui::state::MAX_STATE_BYTES) (`UI_STATE_INVALID`).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::manifest::ui::context::{PathClass, classify};
use crate::protocol::ui_calls::RevealArgs;

/// The job kind of a surface render.
pub const UI_KIND: &str = "plugin.ui";
/// The version of [`UI_KIND`]'s params and result.
pub const UI_KIND_VERSION: u32 = 1;
/// A render's timeout, in seconds (fc §5.4: a surface waits on it).
pub const UI_RENDER_TIMEOUT_S: u16 = 2;
/// The least time between two renders of one surface for one viewer, in milliseconds (plan 8K
/// Decision 6).
pub const UI_RENDER_GAP_MS: u32 = 250;

/// `ui.render`: the surface (its `id` in `contributes.ui`) and the host context its declared
/// dependencies read, path → value, on `project`'s `branch` (a branch id; the host calls of the
/// render read that branch at its head). Decoded leniently (a field from a newer host is ignored).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UiRender {
    pub surface: String,
    #[serde(default)]
    pub context: Map<String, Value>,
    pub project: String,
    pub branch: String,
    /// The ids of the reveal this render opens (8K Task 9, fc §5.15): checked again on the
    /// branch when the person opened it; absent for any other render.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<RevealArgs>,
}

/// What a render answers: the surface's state document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiRenderOut {
    pub state: Value,
}

/// `plugin.ui.render` (a person's client, when a surface becomes visible or a declared
/// dependency changes): `plugin`'s `surface` on `projectId`'s `branch` (`main` when absent), with
/// the host context the client holds (`context`, path → value; the server keeps only what the
/// surface declares, [`render_context`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginUiRenderRequest {
    pub project_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// The plugin's id (`@publisher/name`).
    pub plugin: String,
    /// The surface's `id`.
    pub surface: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<Map<String, Value>>,
    /// The reveal this render opens (`PluginUiStreamItem::Reveal`'s `reveal`, 8K Task 9): sent to
    /// this connection for this project, branch, plugin and surface, checked again now, and its
    /// ids reach the render.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reveal: Option<String>,
    /// What the client's editor shows (arch D50): kept in the record of each action the render
    /// mints and handed to the command a write from it runs (plan 8K Task 10).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_context: Option<super::ClientContext>,
}

/// The answer: the state document as its JSON text (`documentJson`), absent for a surface that
/// declares no `state` (its content is host context alone, and no plugin process runs for it).
/// The document is the plugin's own shape (its surface's `state` schema, an object, at most
/// 64 KiB), which the output conventions cannot type as a value, so it travels as text the
/// client parses.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginUiRenderResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_json: Option<String>,
    /// A reference for each action of the surface's tree as rendered (plan 8K Task 10): a write
    /// from it is `plugin.ui.act` of its reference. Omitted when the tree has none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<super::UiActionRef>,
}

/// The `context` of a render of a surface that declares `depends_on`: each declared path that is
/// a host-context path, its value from `client` (`null` when absent), except `project.id` and
/// `branch.id`, which are the host's `project` and `branch` whatever the client sent. A live
/// source, or any path outside the host-context table, never enters it (fc §5.13), so a change of
/// one reruns nothing.
pub fn render_context(
    depends_on: &[String],
    client: &Map<String, Value>,
    project: &str,
    branch: &str,
) -> Map<String, Value> {
    let mut out = Map::new();
    for path in depends_on {
        if classify(path) != Some(PathClass::Context) {
            continue;
        }
        let value = match path.as_str() {
            "project.id" => Value::String(project.to_owned()),
            "branch.id" => Value::String(branch.to_owned()),
            _ => client.get(path).cloned().unwrap_or(Value::Null),
        };
        out.insert(path.clone(), value);
    }
    out
}

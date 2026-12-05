//! Surface writes (first-class spec §5.4, §5.14, §5.15; plan 8K Task 10): the action references a
//! person's client holds for the actions of the surfaces the server rendered to its connection,
//! the one RPC every surface write goes through (`plugin.ui.act`), the shell's confirmation of a
//! write the host asked a person about (`plugin.ui.confirm`), and the person's per-project choice
//! "let this plugin's surfaces edit this project" (`plugin.ui.edit.set|list`).
//!
//! - **An action reference is the write.** The server mints one per action when it renders a
//!   surface to a connection (`plugin.ui.render`, `plugin.ui.actions`, `plugin.ui.card`): an
//!   opaque 128-bit id whose server-held record names the connection, the origin (a person, or
//!   an agent through a reveal or a card), the plugin, the command, the arguments bound at
//!   render, the project and branch, and the revision and generation it was rendered at. A write
//!   sends only the reference and the gesture inputs its action declares
//!   ([`UiActionRef::inputs`]); every request here refuses any other field (`deny_unknown_fields`).
//! - **Retained renders.** A surface's last [`ACTION_RENDERS_KEPT`] renders on a connection keep
//!   their references, each its own record; a fifth ends the oldest's.
//! - **Confirmation tokens** are one-use, live [`CONFIRM_TOKEN_TTL_MS`], and are confirmed on the
//!   connection that was asked, never through a panel's bridge.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// How many renders of one surface on one connection keep their action references.
pub const ACTION_RENDERS_KEPT: usize = 4;
/// The most actions one render mints references for (a list's items included); the rest of the
/// tree's actions get none and cannot be run from it.
pub const MAX_ACTIONS_PER_RENDER: usize = 256;
/// How long a confirmation token lives, in milliseconds.
pub const CONFIRM_TOKEN_TTL_MS: u64 = 60_000;

/// What a person's editor shows when a command runs (arch D50's `ClientContext`): ids only,
/// never names or paths; times are the model's rationals, in timeline time. Unknown fields are
/// dropped (arch D39). The plugin reads it as context; it never names the command's target,
/// which its arguments do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "CommandClientContext")]
pub struct ClientContext {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection: Option<Vec<ClientSelected>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playhead: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visible: Option<ClientVisible>,
    /// The branch id the ids were read on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// The revision the ids were read at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rev: Option<u64>,
}

/// One selected entity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "CommandClientSelected")]
pub struct ClientSelected {
    pub kind: ClientSelectedKind,
    pub id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "CommandClientSelectedKind")]
pub enum ClientSelectedKind {
    Item,
    Track,
    Asset,
    Marker,
    Transition,
}

/// The visible range of the timeline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "CommandClientVisible")]
pub struct ClientVisible {
    pub from: String,
    pub to: String,
}

/// One action of a rendered surface and its reference: `pointer` is the JSON pointer of the element
/// (a button, drop, tool's commit, menu entry, keybinding or card button) in the plugin's
/// `contributes.ui`, `items` the item index of each list it sits in, outermost first. `inputs`
/// names the gesture inputs a write from it may send (a field's pointer into the command's
/// arguments, a tool's geometry, a menu entry's or tool's context-bound argument, a drop's
/// `drop`); nothing else is accepted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiActionRef {
    pub action_ref: String,
    pub pointer: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<u32>,
    /// The plugin's command it runs, by its manifest name.
    pub command: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inputs: Vec<String>,
}

/// `plugin.ui.act {actionRef, inputs?}`: runs the action `actionRef` names, as the server's
/// record of it says, with the gesture inputs it declares. No `via`, arguments, project, branch,
/// instance or card: they come from the record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginUiActRequest {
    pub action_ref: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inputs: Option<Map<String, Value>>,
}

/// `plugin.ui.confirm {actionRef | instance, token}` (the shell's connection only): runs the
/// write the token binds, once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum PluginUiConfirmRequest {
    Ref(UiConfirmRef),
    Instance(UiConfirmInstance),
}

/// A confirmation of a write from an action reference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiConfirmRef {
    pub action_ref: String,
    pub token: String,
}

/// A confirmation of a write from a panel instance (plan 8K Task 17's).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiConfirmInstance {
    pub instance: String,
    pub token: String,
}

/// `plugin.ui.actions {projectId, branch?, plugin, clientContext?}`: references for the
/// plugin's menu entries, tools' commits and keybindings on that branch, for this connection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginUiActionsRequest {
    pub project_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    pub plugin: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_context: Option<ClientContext>,
}

/// The references `plugin.ui.actions` minted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginUiActions {
    pub actions: Vec<UiActionRef>,
}

/// `plugin.ui.card {projectId, branch?, job, clientContext?}`: the conversation card of a command
/// run (`job`, a `plugin.command` job whose command has a card), its result as the card's state
/// document and references for its buttons, minted with the origin of whoever ran the command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginUiCardRequest {
    pub project_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    pub job: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_context: Option<ClientContext>,
}

/// A conversation card: the plugin, its command, the result as JSON text and its buttons'
/// references.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginUiCard {
    pub plugin: String,
    pub command: String,
    pub document_json: String,
    pub actions: Vec<UiActionRef>,
}

/// `plugin.ui.edit.set {projectId, plugin, allow}` (a person's): "let this plugin's surfaces
/// edit this project", set or cleared.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginUiEditSetRequest {
    pub project_id: String,
    pub plugin: String,
    pub allow: bool,
}

/// `plugin.ui.edit.list {projectId}` (a person's).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginUiEditListRequest {
    pub project_id: String,
}

/// One plugin whose surfaces may edit the project unconfirmed: who allowed it, and when (ms).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiEditRecord {
    pub plugin: String,
    pub set_by: String,
    pub set_at: u64,
}

/// The project's surfaces-edit records.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginUiEditList {
    pub records: Vec<UiEditRecord>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn act_refuses_every_field_but_the_reference_and_inputs() {
        assert!(serde_json::from_value::<PluginUiActRequest>(json!({"actionRef": "a"})).is_ok());
        for extra in [
            "via",
            "args",
            "projectId",
            "branch",
            "instance",
            "card",
            "token",
            "name",
        ] {
            let mut v = json!({"actionRef": "a"});
            v[extra] = json!("x");
            assert!(
                serde_json::from_value::<PluginUiActRequest>(v).is_err(),
                "{extra}"
            );
        }
        assert!(serde_json::from_value::<PluginUiActRequest>(json!({"inputs": {}})).is_err());
    }

    #[test]
    fn confirm_names_one_reference_or_one_instance() {
        let r: PluginUiConfirmRequest =
            serde_json::from_value(json!({"actionRef": "a", "token": "t"})).unwrap();
        assert!(matches!(r, PluginUiConfirmRequest::Ref(_)));
        let i: PluginUiConfirmRequest =
            serde_json::from_value(json!({"instance": "i", "token": "t"})).unwrap();
        assert!(matches!(i, PluginUiConfirmRequest::Instance(_)));
        for bad in [
            json!({"actionRef": "a", "instance": "i", "token": "t"}),
            json!({"actionRef": "a"}),
            json!({"actionRef": "a", "token": "t", "via": "card"}),
        ] {
            assert!(serde_json::from_value::<PluginUiConfirmRequest>(bad).is_err());
        }
    }

    #[test]
    fn confirm_is_never_a_bridge_method() {
        use crate::manifest::ui::panels::{BRIDGE_METHODS, RESERVED_BRIDGE_METHODS};
        for m in BRIDGE_METHODS.iter().chain(RESERVED_BRIDGE_METHODS) {
            assert!(!m.contains("confirm") && !m.starts_with("plugin."), "{m}");
        }
    }
}

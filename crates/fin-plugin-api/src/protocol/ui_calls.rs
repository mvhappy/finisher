//! The plugin UI host calls and their client side (first-class spec §5.4, §5.9, §5.15, §6.4; plan
//! 8K Task 9): `ui.state.set`, `ui.notify` and `ui.reveal`, which a running command, job or hook
//! of a plugin makes about its own surfaces; `plugin.ui.reveal`, the same reveal as an RPC an
//! agent or a person may call; and `plugin.ui.subscribe`, the stream a person's client reads them
//! from.
//!
//! - **State travels as JSON text** (`documentJson`), as `plugin.ui.render` answers it: a state is
//!   the plugin's own shape, which the output conventions cannot type (owner, 2026-12-04).
//! - **A reveal's `args` are ids only**: at most [`MAX_REVEAL_ARGS`] names, each one id or at
//!   most [`MAX_REVEAL_IDS`] of them, every id [`id_ok`] (no text). The host resolves every id on
//!   the reveal's branch before anything is sent, and again when the person opens it.
//! - **Budgets** (fc §6.4): `ui.state.set` [`STATE_SET_PER_SECOND`] a second per surface;
//!   `ui.notify` and `ui.reveal` share one budget per plugin, [`NOTICE_PER_10S`] per 10 s and
//!   [`NOTICE_PER_MINUTE`] a minute; the excess is dropped, counted and answered
//!   `UI_RATE_LIMITED {retryAfterMs}`, and a repeated reveal collapses into the one sent.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `ui.state.set` calls a second, per surface.
pub const STATE_SET_PER_SECOND: u32 = 4;
/// `ui.notify` and `ui.reveal` calls per 10 s, per plugin (one shared budget).
pub const NOTICE_PER_10S: u32 = 1;
/// `ui.notify` and `ui.reveal` calls a minute, per plugin (the same budget).
pub const NOTICE_PER_MINUTE: u32 = 6;
/// How long a reveal collapses an identical one (same plugin, surface, project, branch and
/// arguments), in milliseconds.
pub const REVEAL_COLLAPSE_MS: u32 = 60_000;
/// The most argument names a reveal carries.
pub const MAX_REVEAL_ARGS: usize = 8;
/// The most ids one reveal argument carries.
pub const MAX_REVEAL_IDS: usize = 16;

/// `ui.state.set` → `{}`: the state document of one of the calling plugin's surfaces (a status
/// item or pane that declares `state`), as JSON text, checked against the surface's schema and
/// 64 KiB (`UI_STATE_INVALID`). It is kept under the calling job's authority: what a command an
/// agent ran sets is never a person's (fc §5.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiStateSet {
    pub surface: String,
    /// The state document, as JSON text.
    pub document_json: String,
}

/// `ui.notify` → `{}`: one of the calling plugin's toasts (`ui.surfaces.toasts`, by `id`), shown
/// to the people watching the job's project, labelled with the plugin; never into an agent's
/// session (fc §5.9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiNotify {
    pub toast: String,
}

/// One reveal argument: an id, or a list of ids.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum RevealArg {
    One(String),
    Many(Vec<String>),
}

impl RevealArg {
    /// Its ids, in order.
    pub fn ids(&self) -> Vec<&str> {
        match self {
            RevealArg::One(id) => vec![id.as_str()],
            RevealArg::Many(ids) => ids.iter().map(String::as_str).collect(),
        }
    }
}

/// A reveal's arguments: name → id or ids.
pub type RevealArgs = BTreeMap<String, RevealArg>;

/// `ui.reveal` → `{}`: asks the clients of the people viewing the job's project and branch to show
/// one of the calling plugin's revealable surfaces (fc §5.15). Nothing about the surface comes
/// back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UiReveal {
    pub surface: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub args: RevealArgs,
}

impl UiReveal {
    /// The shape check of [`check_args`].
    pub fn check(&self) -> Result<(), String> {
        check_args(&self.args)
    }
}

/// Whether `name` may name a reveal argument: a lower-camel word of at most 32 characters.
pub fn arg_name_ok(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_lowercase())
        && name.len() <= 32
        && chars.all(|c| c.is_ascii_alphanumeric())
}

/// Whether `id` has an id's shape: 1–64 of `A–Z a–z 0–9 _ -` (never text: no space, no dot).
pub fn id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// A reveal's arguments checked for shape (ids only, fc §5.15); the problem otherwise.
pub fn check_args(args: &RevealArgs) -> Result<(), String> {
    if args.len() > MAX_REVEAL_ARGS {
        return Err(format!("at most {MAX_REVEAL_ARGS} arguments"));
    }
    for (name, arg) in args {
        if !arg_name_ok(name) {
            return Err(format!("argument name {name:?} is not a lower-camel word"));
        }
        let ids = arg.ids();
        if ids.is_empty() || ids.len() > MAX_REVEAL_IDS {
            return Err(format!(
                "argument {name} holds {} ids; 1 to {MAX_REVEAL_IDS}",
                ids.len()
            ));
        }
        if let Some(bad) = ids.iter().find(|id| !id_ok(id)) {
            return Err(format!("argument {name} holds {bad:?}, which is not an id"));
        }
    }
    Ok(())
}

/// Every id of `args`, in name order.
pub fn arg_ids(args: &RevealArgs) -> Vec<&str> {
    args.values().flat_map(RevealArg::ids).collect()
}

/// `plugin.ui.reveal` (fc §5.15): `plugin`'s `surface` revealed to the people viewing
/// `projectId`'s `branch`, bound to the caller's reach there. An agent's call meets the command
/// rules (`plugin:<id>/reveal:<surface>`, M5, M6) and is only ever a suggestion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginUiRevealRequest {
    pub project_id: String,
    pub branch: String,
    /// The plugin's id (`@publisher/name`).
    pub plugin: String,
    pub surface: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub args: RevealArgs,
}

/// `plugin.ui.subscribe` (a person's client, `project.read`): the plugin UI events of `projectId`
/// while the client views `branch`; `plugin.ui.subscribe.update` moves it to another branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginUiSubscribeRequest {
    pub project_id: String,
    pub branch: String,
}

/// How a client shows a reveal: a person's own reveal opens the surface on that person's own
/// connections; every other viewer, and anyone else's reveal, gets a host-drawn suggestion naming
/// the plugin, which never takes focus (fc §5.7, §5.15).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum RevealMode {
    Open,
    Suggest,
}

/// Whose call raised a toast or reveal, as the server recorded it: a person's (the console, a
/// paired device), an agent session's, or anyone else's (`fin`, an MCP client, the server's own).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum UiOrigin {
    Person,
    Agent,
    Other,
}

/// One item of `plugin.ui.subscribe`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PluginUiStreamItem {
    /// A plugin's toast (`ui.notify`), for the people watching the project.
    #[serde(rename_all = "camelCase")]
    Toast {
        plugin: String,
        toast: String,
        project_id: String,
        origin: UiOrigin,
    },
    /// A reveal (`ui.reveal`, `plugin.ui.reveal`) for this client's project and branch; `reveal`
    /// is what the open names (`plugin.ui.render`'s `reveal`).
    #[serde(rename_all = "camelCase")]
    Reveal {
        reveal: String,
        plugin: String,
        surface: String,
        project_id: String,
        branch: String,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        args: RevealArgs,
        mode: RevealMode,
        origin: UiOrigin,
    },
    /// A surface's state changed under this client's authority (`ui.state.set`), as JSON text.
    #[serde(rename_all = "camelCase")]
    StateChanged {
        plugin: String,
        surface: String,
        project_id: String,
        branch: String,
        document_json: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn args(v: serde_json::Value) -> RevealArgs {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn reveal_args_are_ids_only() {
        assert!(check_args(&args(json!({ "takes": ["a1_x", "a2_x"], "item": "i1" }))).is_ok());
        assert!(check_args(&args(json!({ "note": "hello world" }))).is_err());
        assert!(check_args(&args(json!({ "note": "a.b" }))).is_err());
        assert!(check_args(&args(json!({ "Bad": "i1" }))).is_err());
        assert!(check_args(&args(json!({ "empty": [] }))).is_err());
        let many: Vec<String> = (0..17).map(|i| format!("i{i}")).collect();
        assert!(check_args(&args(json!({ "ids": many }))).is_err());
        let names: serde_json::Map<_, _> = (0..9).map(|i| (format!("a{i}"), json!("i1"))).collect();
        assert!(check_args(&args(serde_json::Value::Object(names))).is_err());
        // Neither a number nor an object is an id.
        assert!(serde_json::from_value::<RevealArgs>(json!({ "n": 3 })).is_err());
        assert!(serde_json::from_value::<RevealArgs>(json!({ "o": { "id": "i1" } })).is_err());
    }

    #[test]
    fn events_carry_state_as_text() {
        let e = PluginUiStreamItem::StateChanged {
            plugin: "@a/b".into(),
            surface: "s".into(),
            project_id: "p".into(),
            branch: "b".into(),
            document_json: "{\"rows\":[]}".into(),
        };
        assert_eq!(
            serde_json::to_value(&e).unwrap(),
            json!({ "kind": "stateChanged", "plugin": "@a/b", "surface": "s", "projectId": "p", "branch": "b", "documentJson": "{\"rows\":[]}" })
        );
    }
}

//! What a refresh changed in the installed plugins, and the updates that wait for a person
//! because they ask for more (owner decision 2026-11-30, Gitea #877): an installed row's
//! `pendingUpdate` (`plugin.list`, `plugin.info`), a refresh's `applied.pending`, and a bundled
//! plugin's `asksMore`, the notice of an app update that replaced it with a version asking for more.

use crate::registry_output::UnixMs;
use fin_plugin_api::permission::Permission;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// One permission an update widens: the same `perm`, granting more. fin-plugin-api's `Widening`
/// as an output, closed as every output object is, and keyed `granted`/`asked` because `from` and
/// `to` are strings in every other output (OUTPUT_KEY_TYPE).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Widening {
    /// What the installed version was granted.
    pub granted: Permission,
    /// What the update asks for instead.
    pub asked: Permission,
}

/// An update a person's refresh found and did not install (`PendingUpdateSchema`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PendingUpdate {
    pub version: String,
    pub registry_id: String,
    /// Permissions the version adds.
    pub added: Vec<Permission>,
    /// Permissions of one key the version widens.
    pub widened: Vec<Widening>,
    /// The overall risk rises.
    pub risk_up: bool,
    /// When the refresh found it.
    pub found_at: UnixMs,
}

/// One pending update in a refresh's answer (`PendingFoundSchema`): the plugin, the installed
/// version it would replace, and the update.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PendingFound {
    pub id: String,
    pub from: String,
    pub version: String,
    pub registry_id: String,
    pub added: Vec<Permission>,
    pub widened: Vec<Widening>,
    pub risk_up: bool,
    pub found_at: UnixMs,
}

/// The app update replaced a bundled plugin with a version that asks for more
/// (`BundledAsksMoreSchema`): installed, the app update being the acceptance; shown once.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BundledAsksMore {
    pub from: String,
    pub added: Vec<Permission>,
    pub widened: Vec<Widening>,
    pub risk_up: bool,
}

/// What the refreshes changed in the installed plugins (`RefreshApplied`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RefreshApplied {
    /// Versions a signed `disable` advisory revoked (#571: `revoked` is a yes/no elsewhere).
    pub revocations: Vec<Revoked>,
    /// Content packs updated automatically (a person's refresh only).
    pub updates: Vec<Updated>,
    /// Updates that wait for a person because they ask for more (a person's refresh only, #877).
    #[serde(default)]
    pub pending: Vec<PendingFound>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Revoked {
    pub id: String,
    pub version: String,
    pub advisory: String,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Updated {
    pub id: String,
    pub from: String,
    pub to: String,
}

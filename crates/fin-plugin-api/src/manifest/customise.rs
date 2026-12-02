//! The customisation contributions (8I plan Task 2): `settings` (first-class spec §3.12),
//! `profiles` (§4.7) and `suggestions` (§3.5, §4.5). Typed here and checked by
//! `validate::customise` once a host consumes the kind; no host does until 8I Tasks 12–14 add
//! their `HOST_FEATURES` rows.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// What a setting's value is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum SettingType {
    Bool,
    Int,
    Number,
    /// At most `maxLength` characters (required, at most 1024).
    String,
    /// One of `values`.
    Enum,
    /// The name of one of the plugin's declared `secrets`, never a value; refused until 8G
    /// types `secrets` (`secretsUnavailable`).
    SecretRef,
}

/// A layer a setting may be set in (§3.12; owner answer 3 names the spec body's `workspace`
/// layer `server`, which the decoder still accepts).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum SettingScope {
    /// This server's shared defaults.
    #[serde(alias = "workspace")]
    Server,
    /// A person's own choices.
    User,
    /// A trusted project file (§4.6); never a `secretRef`.
    Project,
}

/// One of a plugin's own settings (§3.12), `@publisher/name:<key>`; a plugin reads only its own
/// keys, in `PluginContext.settings` (8I Task 12).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SettingContribution {
    /// `[a-z][A-Za-z0-9]*` segments joined by `.`, at most 64 bytes, unique in the plugin.
    pub key: String,
    #[serde(rename = "type")]
    pub value_type: SettingType,
    /// The plugin's default, of `type` and within the bounds.
    pub default: Value,
    /// The least value of an `int` or `number`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    /// The greatest value of an `int` or `number`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    /// A `string`'s most characters, 1 to 1024 (8I Decision 6).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_length: Option<u32>,
    /// An `enum`'s values, each once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub values: Option<Vec<String>>,
    /// A message key in the `en` catalogue.
    pub title: String,
    /// A message key in the `en` catalogue.
    pub description: String,
    /// The layers that may set it, each once, at least one.
    pub scope: Vec<SettingScope>,
    /// Whether a non-human caller of `customise.get` sees it; not by default.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub agent_visible: bool,
}

/// The plugins a profile offers (§4.7): only those it lists, or all except them. Each entry is
/// `@publisher/*` or a plugin id; exactly one of the two is set (an explicit `null` is a schema
/// error, never read as absent).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PluginFilter {
    #[serde(
        default,
        deserialize_with = "list_only",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<String>")]
    pub only: Option<Vec<String>>,
    #[serde(
        default,
        deserialize_with = "list_except",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<String>")]
    pub except: Option<Vec<String>>,
}

fn list_only<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Vec<String>>, D::Error> {
    super::present(d, "plugins.only: null is not a list (leave the key out)")
}

fn list_except<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Vec<String>>, D::Error> {
    super::present(d, "plugins.except: null is not a list (leave the key out)")
}

/// Kernel values by key (class V; not `profiles.active`).
pub type CustomiseValues = BTreeMap<String, Value>;
/// Aliases by alias kind, then short name, to a qualified id.
pub type CustomiseNames = BTreeMap<String, BTreeMap<String, String>>;

/// A named, switchable fragment of customisation (§4.7), `@publisher/name:<name>`. It applies
/// inside the layer that defines it and only fills in what that layer does not set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProfileContribution {
    /// `[a-z0-9][a-z0-9-]{0,63}`, unique in the pack.
    pub name: String,
    /// A message key in the `en` catalogue.
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub values: Option<CustomiseValues>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub names: Option<CustomiseNames>,
    /// Narrows what plugins offer; never grants, enables or stops a hook.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugins: Option<PluginFilter>,
}

/// Values and aliases a pack proposes for a person's `user` layer (§3.5, §4.5): listed in the
/// install plan and written only for the entries the person ticks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SuggestionContribution {
    /// A message key in the `en` catalogue.
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub values: Option<CustomiseValues>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub names: Option<CustomiseNames>,
}

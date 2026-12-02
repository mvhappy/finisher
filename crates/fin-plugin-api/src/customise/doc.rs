//! The layer documents (8I Decision 4) and the project file (first-class spec §4.6). Shapes
//! only: which keys a layer may set, and what it ignores, are the resolver's (finisherd
//! `src/customise/`). A key or alias kind the table does not know still parses, so a file a
//! newer server wrote reads with that entry listed `ignored`.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// `profiles.active` as a layer stores it: qualified profile ids, later entries winning.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ActiveProfiles {
    pub active: Vec<String>,
}

/// One layer's customisation: the `customise` key of `settings.json` (`user`), the whole
/// `server/customise.json` (`server`), and the `local` layer's rows.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CustomiseDoc {
    /// Kernel values by key (`ui.theme`), and plugin settings by `@pub/name:<key>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub values: Option<BTreeMap<String, Value>>,
    /// Aliases by alias kind, then short name, to a qualified id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub names: Option<BTreeMap<String, BTreeMap<String, String>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profiles: Option<ActiveProfiles>,
}

/// What a project file says about plugins: it recommends and narrows, never installs or enables.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProjectPlugins {
    /// Plugin ids offered as suggestions labelled as the project file's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommend: Option<Vec<String>>,
    /// Plugin ids not offered in this project (their hooks keep running).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disable: Option<Vec<String>>,
}

/// `finisher.customise.json` (§4.6), applied only while the project is trusted for it
/// (`customiseHash`, 8I Task 8). Only `projectSettable` keys and aliases apply.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProjectCustomise {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugins: Option<ProjectPlugins>,
    /// One more profile, applied in the `project` layer with the project's limits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub values: Option<BTreeMap<String, Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub names: Option<BTreeMap<String, BTreeMap<String, String>>>,
}

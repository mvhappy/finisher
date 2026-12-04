//! `plugin.ui` v1 diagnostics event payload (plan 8K Task 8): one render of a surface's state
//! document (a `plugin.ui` job), emitted by `finisherd` through `fin-node`'s `recordPlugin`.
//!
//! No state, no context and no surface id in the clear: the plugin is a [`PluginRef`] (named in
//! the clear only when bundled, else the journal's keyed hash) and the surface is the keyed hash
//! of `<plugin id>/<surface id>`. A cached answer runs no job and is not journaled.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::plugin::PluginRef;
use super::plugin_runtime::PluginKeys;
use crate::CoreError;
use crate::events::approx::approx_struct;
use crate::events::class::{Code, Hashed};

/// How a render ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PluginUiOutcome {
    // A state document that passed its schema.
    Ok,
    // A state outside its schema or over 64 KiB (`UI_STATE_INVALID`).
    Invalid,
    // Not done within 2 s (`PLUGIN_TIMEOUT`).
    Timeout,
    // The process crashed, broke the protocol, answered an error, or the host failed.
    Failed,
}

/// `plugin.ui`: one render of a plugin surface (`ui.render`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PluginUiEvent {
    // The plugin (a bundled name or the journal's keyed hash).
    pub plugin: PluginRef,
    // The keyed hash of `<plugin id>/<surface id>`.
    pub surface: Hashed,
    pub outcome: PluginUiOutcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Code")]
    pub code: Option<Code>,
    pub micros: u64,
}
approx_struct!(PluginUiEvent {
    plugin,
    surface,
    outcome,
    code,
    micros
});

/// `plugin.ui`'s keyed field (`surface`); false when the journal keys are unavailable (events
/// off). Any other field (a state, a context) is ignored by `decode_payload`.
pub(crate) fn ui_fields(
    obj: &mut Map<String, Value>,
    plugin_id: &str,
    keys: &PluginKeys,
) -> Result<bool, CoreError> {
    let Some(Value::String(surface)) = obj.remove("surface") else {
        return Err(
            CoreError::new("EVENT_INVALID", "surface is the surface's id")
                .with_details(json!({ "kind": "plugin.ui" })),
        );
    };
    let Some(h) = (keys.hash)(&format!("{plugin_id}/{surface}")) else {
        return Ok(false);
    };
    obj.insert("surface".into(), json!(h.as_str()));
    Ok(true)
}

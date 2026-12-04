//! `plugin.file` v1 diagnostics event payload (plan 8L Task 8, Decision 8): one entry per
//! `plugin.file.run`, emitted by `finisherd` through `fin-node`'s `recordPlugin`.
//!
//! No free text, no file names, no paths, no receipt text and no arguments: the plugin is a
//! [`PluginRef`] (named in the clear only when bundled, else the journal's keyed hash), the
//! command is the keyed hash of `<plugin id>/<command>`, sizes are log₂ buckets
//! ([`super::plugin::log2_bucket`]), and `txId` is an [`IdRef`].

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::plugin::PluginRef;
use super::plugin_runtime::PluginKeys;
use crate::CoreError;
use crate::events::approx::approx_struct;
use crate::events::class::{Code, Hashed, IdRef};

/// Which direction a `plugin.file` run had (Decision 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PluginFileDirection {
    Import,
    Export,
    Publish,
}

/// How a `plugin.file` run ended (Decision 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum PluginFileOutcome {
    // Export placed its files, publish succeeded, or an empty import was a no-op.
    Ok,
    // Import committed as is (or validated with `dryRun`).
    Accepted,
    // Import committed after a rebase.
    Rebased,
    // Import conflicted with a concurrent commit.
    Conflict,
    // Refused by a check (permission, reach, mode, path, file type, size cap, disabled plugin).
    Refused,
    // Arguments, returned ops, or outputs were invalid (`PLUGIN_COMMAND_ARGS`,
    // `PLUGIN_TX_INVALID`, `PLUGIN_OUTPUT_INVALID`, `FILE_OUTPUT_INVALID`).
    Invalid,
    Timeout,
    // Process crashed, broke protocol, was cancelled or interrupted, or host error.
    Failed,
}

/// `plugin.file`: one run of a plugin file command (`plugin.file.run`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PluginFileEvent {
    // The plugin (a bundled name or the journal's keyed hash).
    pub plugin: PluginRef,
    // The keyed hash of `<plugin id>/<command>`.
    pub command: Hashed,
    pub direction: PluginFileDirection,
    pub outcome: PluginFileOutcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Code")]
    pub code: Option<Code>,
    /// Input bytes as a log₂ bucket (`log2_bucket`; import and publish).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "u8")]
    pub bytes_in_log2: Option<u8>,
    /// Total exported bytes as a log₂ bucket (`log2_bucket`; export).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "u8")]
    pub bytes_out_log2: Option<u8>,
    /// Number of files placed by an export.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "u16")]
    pub files_out: Option<u16>,
    // The committed transaction (import only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "IdRef")]
    pub tx_id: Option<IdRef>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dry_run: bool,
    pub micros: u64,
}
approx_struct!(PluginFileEvent {
    plugin,
    command,
    direction,
    outcome,
    code,
    bytes_in_log2,
    bytes_out_log2,
    files_out,
    tx_id,
    dry_run,
    micros
});

fn invalid(m: impl Into<String>) -> CoreError {
    CoreError::new("EVENT_INVALID", m).with_details(json!({ "kind": "plugin.file" }))
}

/// `plugin.file`'s keyed fields (`command`, optional `txId`); false when the journal keys are
/// unavailable (events off). Unknown fields (e.g. any file name or receipt text) are ignored by
/// `decode_payload`.
pub(crate) fn file_fields(
    obj: &mut Map<String, Value>,
    plugin_id: &str,
    keys: &PluginKeys,
) -> Result<bool, CoreError> {
    let Some(Value::String(command)) = obj.remove("command") else {
        return Err(invalid("command is the file command's name"));
    };
    let Some(h) = (keys.hash)(&format!("{plugin_id}/{command}")) else {
        return Ok(false);
    };
    obj.insert("command".into(), json!(h.as_str()));
    match obj.remove("txId") {
        None | Some(Value::Null) => {}
        Some(Value::String(tx)) => match (keys.id_ref)(&tx) {
            Some(r) => {
                obj.insert("txId".into(), json!(r.as_str()));
            }
            None => return Ok(false),
        },
        Some(_) => return Err(invalid("txId is a string")),
    }
    Ok(true)
}

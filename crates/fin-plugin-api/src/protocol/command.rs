//! A `plugin.command` v1 job's params and result (spec §3.6 `command.run`, §3.8).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A command run: the host has checked `args` against the command's schema and pinned `rev`
/// to the head of `branch`. Decoded leniently (a field from a newer host is ignored).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CommandRun {
    /// The command's name in the manifest (not the `plugin:<id>/` registry name).
    pub command: String,
    pub args: Value,
    pub project: String,
    pub branch: String,
    pub rev: u64,
    /// The host's handle on the snapshot it read for this run at submit (opaque to plugins):
    /// every page the run reads comes from that snapshot, of this run only, so a rewind or
    /// rebuild that reaches `rev` again in a newer history is never served from an older one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<String>,
    /// The history generation of the snapshot the host read at submit (host bookkeeping, never
    /// given to the plugin): a card on the run's result mints its actions at `rev` in it, and
    /// none in another or without it (plan 8K Task 10).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation: Option<super::SeenGeneration>,
    /// What the invoker's editor showed (arch D50): the caller's own for `plugin.command.run`,
    /// the viewer's at render for a surface write (plan 8K Task 10). Context only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_context: Option<super::ClientContext>,
}

/// What a command returns, at most one envelope line (1 MiB). `tx` is committed by the host
/// under the invoker with `baseRev = rev` and `via` set by the host only; plugins propose,
/// fin-core decides (spec §2.5).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum CommandOut {
    /// A transaction of fin-core ops (only from a command whose manifest says `writes`).
    Tx {
        ops: Vec<fin_core::Op>,
        /// The model schema the ops are written in: the plugin's own fin-core (or core-types),
        /// which the SDKs stamp (audit PLUG-1). The host accepts its own schema and an older
        /// one whose steps up are identities for client ops, as for a client's transaction;
        /// any other is `SCHEMA_VERSION`. Absent: the host's own.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        schema_version: Option<u32>,
        /// The oldest model schema that reads these ops (#720, owner ruling option 1),
        /// `fin_core::upgrade::floor_for` of `schema_version`: a host one step behind the plugin
        /// that meets it reads the ops strictly and commits them at its own version. The SDKs
        /// set it only for a host announcing [`crate::features::TX_FLOOR`] (one built before it
        /// refuses the key); absent: `schema_version` itself.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min_schema_version: Option<u32>,
    },
    /// Data returned to the caller as is.
    Data { value: Value },
}

impl CommandOut {
    /// A transaction of `ops` stamped with this build's model schema, without its floor: the
    /// form every host reads (the SDKs add the floor for a host that announces
    /// [`crate::features::TX_FLOOR`], [`CommandOut::with_floor_for`]).
    pub fn tx(ops: Vec<fin_core::Op>) -> CommandOut {
        CommandOut::Tx {
            ops,
            schema_version: Some(fin_core::model::SCHEMA_VERSION),
            min_schema_version: None,
        }
    }

    /// This result as sent to a host (#720): a `tx` at this build's model schema carries its
    /// floor (`floor_for(SCHEMA_VERSION)`) when `host_reads_floor` (the host announces
    /// [`crate::features::TX_FLOOR`]), and never otherwise, so a host built before the key
    /// gets exactly the form it always read. A `tx` at another schema keeps the floor it set
    /// only for such a host too; `data` is unchanged.
    pub fn with_floor_for(self, host_reads_floor: bool) -> CommandOut {
        match self {
            CommandOut::Tx {
                ops,
                schema_version,
                min_schema_version,
            } => {
                let ours = schema_version == Some(fin_core::model::SCHEMA_VERSION);
                let floor = match (host_reads_floor, min_schema_version) {
                    (false, _) => None,
                    (true, None) if ours => {
                        fin_core::upgrade::floor_for(fin_core::model::SCHEMA_VERSION)
                    }
                    (true, set) => set,
                };
                CommandOut::Tx {
                    ops,
                    schema_version,
                    min_schema_version: floor,
                }
            }
            data => data,
        }
    }
}

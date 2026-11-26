//! The `history` group's answers (arch D54 outputs, #325 Task 4a): `checkpoint`, `undo`,
//! `redo`, `merge`, `cherry-pick`, `drop`, `revert` and `log`, as [`super::history`] and
//! [`super::log`] build them. Parts that are the store's own records (a placement, a
//! conflict, an op, a change) are its values as it sends them (`fin-core`'s types, which do
//! not refuse unknown keys).

use std::collections::BTreeMap;

use fin_core::branch::BranchState;
use fin_store::wire::SetAside;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A committed record: `{rev, txId}`, plus `dryRun` when it was planned only (`checkpoint`,
/// `branch rename`, `branch archive`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecordOutput {
    pub rev: u64,
    pub tx_id: String,
    #[serde(default)]
    pub dry_run: Option<bool>,
}

/// The fields every history result carries (`undo`, `redo`, `cherry-pick`, `revert`), then
/// the list the command names.
macro_rules! history_result {
    ($(#[$doc:meta])* $name:ident $(, $list:ident, $total:ident)?) => {
        $(#[$doc])*
        #[derive(Debug, Serialize, Deserialize, JsonSchema)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        pub struct $name {
            /// The last record's rev; `null` when nothing was committed (`noOp` says why).
            #[serde(deserialize_with = "crate::registry_output::nullable")]
            #[schemars(required, transform = crate::registry_output::or_null)]
            pub rev: Option<u64>,
            #[serde(deserialize_with = "crate::registry_output::nullable")]
            #[schemars(required, transform = crate::registry_output::or_null)]
            pub tx_id: Option<String>,
            /// Where each item a ripple restore or move put back went (`fin_core`'s
            /// `Placement`), at most 20.
            pub placements: Vec<fin_core::rebase::placement::Placement>,
            #[serde(default)]
            pub placements_total: Option<usize>,
            /// One line on the relocated items, when one was relocated.
            #[serde(default)]
            pub notice: Option<String>,
            /// Why nothing was committed (`ALREADY_PRESENT`, `ALREADY_REVERTED`).
            #[serde(default)]
            pub no_op: Option<String>,
            #[serde(default)]
            pub dry_run: Option<bool>,
            $(
                pub $list: Vec<String>,
                #[serde(default)]
                pub $total: Option<usize>,
            )?
        }
    };
}

history_result!(
    /// `fin undo`: `undone`, the units undone (at most 20).
    UndoOutput, undone, undone_total
);
history_result!(
    /// `fin redo`: `redone`, the undo reversed.
    RedoOutput, redone, redone_total
);
history_result!(
    /// `fin revert`: `reverted`, the records reverted.
    RevertOutput, reverted, reverted_total
);
history_result!(
    /// `fin cherry-pick`.
    CherryPickOutput
);

/// `fin merge`: the store's merge report, its records summarised.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MergeOutput {
    pub merge: MergeSummary,
}

/// A `MergeReport` (fin-store) less its committed records: `recordsTotal` counts them, `rev` is the
/// last one's (`null` when none); each list cut to 20 with `<key>Total`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MergeSummary {
    pub merge_id: String,
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub rev: Option<u64>,
    pub records_total: usize,
    pub merged: Vec<String>,
    #[serde(default)]
    pub merged_total: Option<usize>,
    /// Conflicts (`fin_core`'s `Conflict`) left on the source.
    pub skipped: Vec<fin_core::Conflict>,
    #[serde(default)]
    pub skipped_total: Option<usize>,
    pub excluded: Vec<fin_core::Conflict>,
    #[serde(default)]
    pub excluded_total: Option<usize>,
    #[serde(default)]
    pub not_included: Option<Vec<String>>,
    #[serde(default)]
    pub not_included_total: Option<usize>,
    /// The source txIds left out as already present: the target's assets hold the values their
    /// `asset.hash` and `asset.update` ops set (arch D40, #639).
    #[serde(default)]
    pub present: Option<Vec<String>>,
    #[serde(default)]
    pub present_total: Option<usize>,
    pub source_state: BranchState,
    pub dry_run: bool,
    #[serde(default)]
    pub origins: Option<Vec<String>>,
    pub placements: Vec<fin_core::rebase::placement::Placement>,
    #[serde(default)]
    pub placements_total: Option<usize>,
    #[serde(default)]
    pub notice: Option<String>,
}

/// `fin drop`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DropOutput {
    pub drop: DropRecord,
}

/// The `drop` record, with what it dropped (or undropped, `--undo`) from `from` for `into`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DropRecord {
    pub rev: u64,
    pub tx_id: String,
    #[serde(default)]
    pub dry_run: Option<bool>,
    pub from: String,
    pub into: String,
    #[serde(default)]
    pub dropped: Option<Vec<String>>,
    #[serde(default)]
    pub undropped: Option<Vec<String>>,
}

/// `fin log`: a page of the branch's records, one record, or where one was set aside; `kind`
/// says which (#571).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum LogOutput {
    Page(LogPage),
    Record(Box<LogRecord>),
    SetAside(LogSetAside),
}

/// The branch's records, newest first; `next`: the command for the older page, `null` at the
/// first record.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LogPage {
    pub branch: String,
    pub head: u64,
    /// The rev the page was read at: the head, under the key every read answers (#688).
    pub rev: u64,
    pub records: Vec<LogLine>,
    #[serde(deserialize_with = "crate::registry_output::nullable")]
    #[schemars(required, transform = crate::registry_output::or_null)]
    pub next: Option<String>,
}

/// `fin log <txId>`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LogRecord {
    pub tx: LogEntry,
}

/// `fin log <txId>` of a record set aside.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LogSetAside {
    pub tx_id: String,
    pub set_aside: SetAside,
}

/// A record's fields in a page and alone: the record's link fields (`fin_core::record::Link`)
/// inlined, `kind` among them; then each form's own.
macro_rules! log_entry {
    ($(#[$doc:meta])* $name:ident { $($body:tt)* }) => {
        $(#[$doc])*
        #[derive(Debug, Serialize, Deserialize, JsonSchema)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        pub struct $name {
            pub rev: u64,
            pub tx_id: String,
            /// `edit`, or the link's kind (`undo`, `merge`, `branchSet`, …).
            pub kind: String,
            pub author: String,
            pub branch: String,
            /// Who the record was written through (`fin_core`'s `Via`).
            #[serde(default)]
            pub via: Option<fin_core::Via>,
            #[serde(default)]
            pub undoes: Option<Vec<String>>,
            #[serde(default)]
            pub undoes_total: Option<usize>,
            #[serde(default)]
            pub redoes: Option<String>,
            #[serde(default)]
            pub merge_id: Option<String>,
            #[serde(default)]
            pub from: Option<String>,
            #[serde(default)]
            pub origin: Option<String>,
            #[serde(default)]
            pub origin_hash: Option<String>,
            #[serde(default)]
            pub recovers: Option<String>,
            #[serde(default)]
            pub reverts: Option<String>,
            #[serde(default)]
            pub name: Option<String>,
            #[serde(default)]
            pub branch_id: Option<String>,
            #[serde(default)]
            pub fork_seq: Option<u64>,
            #[serde(default)]
            pub fork_hash: Option<String>,
            #[serde(default)]
            pub epoch: Option<u64>,
            #[serde(default)]
            pub archived: Option<bool>,
            /// A `branch` record's parent and creating device's hash (format 4, spec 4 §4.9.2).
            #[serde(default)]
            pub parent: Option<String>,
            /// A `branch` record's creating device, or a transfer's new appender (spec 4 §4.9.4).
            #[serde(default)]
            pub appender: Option<String>,
            /// A transfer's or foreign archive's `{seq, hash}`, the link's `at` (spec 4 §4.9.4;
            /// renamed: `at` is a string elsewhere, #571).
            #[serde(default)]
            #[schemars(extend("x-stored" = true))]
            pub at_head: Option<fin_core::LogPos>,
            /// A `merge` record's source head, `{seq, hash}` (format 4).
            #[serde(default)]
            #[schemars(extend("x-stored" = true))]
            pub source_at: Option<fin_core::LogPos>,
            #[serde(default)]
            pub drops: Option<Vec<String>>,
            #[serde(default)]
            pub drops_total: Option<usize>,
            #[serde(default)]
            pub undrops: Option<Vec<String>>,
            #[serde(default)]
            pub undrops_total: Option<usize>,
            $($body)*
        }
    };
}

log_entry!(
    /// One record in a page: how many ops and changes it holds (`fin log <txId>` lists them).
    LogLine {
        pub ops_total: usize,
        pub changes_total: usize,
    }
);

log_entry!(
    /// One record (`fin log <txId>`): its ops and changes (`fin_core`'s), with `shifts` and
    /// `bindings`, each cut to 20 with `<key>Total`.
    LogEntry {
        #[schemars(extend("x-stored" = true))]
        pub ops: Vec<fin_core::Op>,
        #[serde(default)]
        pub ops_total: Option<usize>,
        #[schemars(extend("x-stored" = true))]
        pub changes: Vec<fin_core::Change>,
        #[serde(default)]
        pub changes_total: Option<usize>,
        #[schemars(extend("x-stored" = true))]
        pub shifts: Vec<fin_core::Shift>,
        #[serde(default)]
        pub shifts_total: Option<usize>,
        pub bindings: BTreeMap<String, String>,
        #[serde(default)]
        pub bindings_total: Option<usize>,
    }
);

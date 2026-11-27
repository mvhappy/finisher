//! The details of `CONFLICT`: a write that cannot be carried to the head. Every key is optional:
//! the rebase's conflicts, the store's and the server's refusals each send a few, by `reason`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::details_type;

details_type! {
    /// `CONFLICT`.
    /// - A rebase, merge, pick or revert (`rebase::Conflicts`): the first conflict's `reason`,
    ///   `opIndex`, `againstTx` (null at the head) and `txId`, and every conflict as `conflicts`
    ///   (`rebase::Conflict`s, any JSON: each one's `details` are its refusal's own); `fin merge`
    ///   pages them (`conflictsTotal`, `conflictsFrom`, `conflictsNext`, `commands/refusal.rs`),
    ///   a `seenRev` write adds the window it was read in (`seen`, fin-store `seen_window`) and
    ///   `fin` one line per conflict naming the change since (`lines`, `commands/fixes.rs`
    ///   `seen_conflict_then`), and an undo or redo the `author` and `branch` whose stack it looked at (`fin`
    ///   `commands/history.rs`).
    /// - `reason: headMoved`: the head is `head`, not the `expected` rev (or `expectHead`).
    ///   `branchMerged`: the `branch` was merged. `TIMELINE_GONE`: `timeline` read at `rev` is not
    ///   on the `head`. `contentMismatch`: a placed file at `path` holds other bytes.
    ///   `assetEdited`: `asset` changed while it was relinked. `droppedByOther`: review item
    ///   `itemId`'s `txId` was dropped by `droppedBy` in `dropTx`.
    /// - An agent's call: `decisionLate` (`late`, the `rule`), `targetChanged`,
    ///   `targetMoved`, `fileInUse` (`path`); a rollback that is `notReversible` (`why`,
    ///   `branch`, the undo `tx`, `afterSeq`, the units it `got`).
    /// - An agent session's rollback that stopped on a `branch` (the agent's `rollback.ts`, beside
    ///   the failure's own details): its `sessionId`, the run it rolled back to (`toRun`), the
    ///   branches `redone`, and for a restore that failed part way `partial`, `redoFailed` and the
    ///   units still `undone`.
    /// - A plugin command's commit (`fin`'s `plugin_cmd`): its `name`, the `rev` it saw and the
    ///   `ops` it proposed (any JSON), beside the store's details.
    "CONFLICT" ConflictDetails {} ? {
        reason: String,
        op_index: u64,
        base_rev: u64,
        against_tx: String,
        tx_id: String,
        conflicts: Value,
        conflicts_total: u64,
        conflicts_from: u64,
        conflicts_next: String,
        seen: Value,
        lines: Vec<String>,
        author: String,
        branch: String,
        expected: u64,
        expect_head: u64,
        head: u64,
        rev: u64,
        timeline: String,
        path: String,
        asset: String,
        item_id: String,
        dropped_by: String,
        drop_tx: String,
        late: String,
        rule: String,
        why: String,
        tx: String,
        after_seq: u64,
        got: Vec<String>,
        name: String,
        ops: Value,
        session_id: String,
        to_run: u64,
        redone: Vec<String>,
        partial: bool,
        redo_failed: Vec<RedoFailed>,
        undone: Vec<String>,
        line: u64, job: String, fix: String,
    }
}

/// A branch an agent's rollback could not restore (`redoFailed`): the code its redo failed with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RedoFailed {
    pub branch: String,
    pub code: String,
}

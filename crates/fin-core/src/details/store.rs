//! The details of the store feature's codes the kernel raises: branch names, undo and redo,
//! replay, and the format and schema refusals of stored and sent documents (their rows are in
//! `fin-errors` `codes/store.rs`). Each takes the job relays, and a record's the import relay's
//! `seq` and `segment` (module docs of [`super`]).

use serde_json::Value;

use crate::details_type;

details_type! {
    /// `BRANCH_AMBIGUOUS` (`branch`): a branch name two active branches hold; `candidates` each
    /// as `<name>#<id>`.
    "BRANCH_AMBIGUOUS" BranchAmbiguous {
        name: String,
        candidates: Vec<String>,
    } ? { line: u64, job: String, asset: String, fix: String }
}

details_type! {
    /// `NOTHING_TO_UNDO` (`history::undo`): stack `stack` of `author` has nothing to undo on
    /// `branch` (after `checkpointSeq` for an undo to a checkpoint). An agent's rollback adds its
    /// own keys, as `CONFLICT`'s.
    "NOTHING_TO_UNDO" NothingToUndo {
        branch: String,
        author: String,
    } ? {
        stack: String,
        checkpoint_seq: u64,
        session_id: String,
        to_run: u64,
        redone: Vec<String>,
        partial: bool,
        redo_failed: Vec<crate::details::conflict::RedoFailed>,
        undone: Vec<String>,
        line: u64, job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `NOTHING_TO_REDO` (`history::undo`): stack `stack` of `author` has nothing to redo on
    /// `branch`, or its top `undo` was written by `undoAuthor` (`reason: foreignUndo`).
    "NOTHING_TO_REDO" NothingToRedo {
        branch: String,
        author: String,
    } ? {
        stack: String,
        reason: String,
        undo: String,
        undo_author: String,
        session_id: String,
        to_run: u64,
        redone: Vec<String>,
        partial: bool,
        redo_failed: Vec<crate::details::conflict::RedoFailed>,
        undone: Vec<String>,
        line: u64, job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `REPLAY_FAILED`: committed tx `txId` does not replay (`cause`, the replay's error: any
    /// JSON, an error of its own), or a stored record is not the row it is stored as (`seq`,
    /// `branch` against the record's `recordSeq`, `recordTxId`, `recordBranch`).
    "REPLAY_FAILED" ReplayFailed {
        tx_id: String,
    } ? {
        cause: Value,
        seq: u64,
        branch: String,
        record_seq: u64,
        record_tx_id: String,
        record_branch: String,
        segment: String,
        line: u64, job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `SCHEMA_VERSION`: a document of a model schema this code cannot read or upgrade: a
    /// `kind` (`record`, `snapshot`, …) at `schemaVersion` with no step to `supported`, or one
    /// that is a pre-release format (`txId` as stored: any JSON); a transaction or ops at
    /// `actual` where `expected` is read (`reason` `skewBreaking`, `assetLocation`,
    /// `newInSchema9`; the `op` and `opIndex` it fails at); a project file's (`path`); `fin`'s
    /// probed `field`.
    "SCHEMA_VERSION" SchemaVersion {} ? {
        kind: String,
        schema_version: u64,
        supported: u64,
        tx_id: Value,
        expected: u64,
        actual: u64,
        reason: String,
        op: String,
        op_index: u64,
        base_rev: u64,
        path: String,
        field: String,
        seq: u64, segment: String, line: u64, job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `NEWER_FORMAT`: a `kind` of document written by a newer model: at `schemaVersion` (needing
    /// `minSchemaVersion`) where this code reads `supported`, `class` `breaking` or `additive`; a
    /// record of an unknown `recordKind`; a record (`txId`, on `branch` from `sinceSeq`) or a
    /// branch (from `sinceSeq` or the client's `sinceRev`) read only in part.
    "NEWER_FORMAT" NewerFormat {
        kind: String,
        supported: u64,
    } ? {
        schema_version: u64,
        min_schema_version: u64,
        class: String,
        record_kind: String,
        tx_id: String,
        branch: String,
        since_seq: u64,
        since_rev: u64,
        seq: u64, segment: String, line: u64, job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `INVALID_FORMAT`: a stored or sent document that does not decode or breaks its format: a
    /// `kind` (`record`, `snapshot`, `sp2Tx`) at `schemaVersion` (`txId` as stored: any JSON; a
    /// migrated record's `rev`), or what the client core was given (`what`: `rev`, `proposal`,
    /// `sha256`, `error`); `reason` says what is wrong. The preview's own checks send `{}`.
    "INVALID_FORMAT" InvalidFormat {} ? {
        kind: String,
        schema_version: u64,
        tx_id: Value,
        rev: u64,
        what: String,
        reason: String,
        seq: u64, segment: String, line: u64, job: String, asset: String, fix: String,
    }
}

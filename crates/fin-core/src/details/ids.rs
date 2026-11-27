//! The details of the id, placeholder and name refusals, and of `NOT_FOUND` (raised for
//! entities here and for other things in many crates and in the server). Each takes the op and
//! job relays (module docs of [`super`]).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::details_type;

details_type! {
    /// `UNBOUND_PLACEHOLDER`: a placeholder no earlier op of the transaction binds, or one a
    /// stored record has no binding for (replay, `record`, a migration: `opIndex` and `rev`);
    /// an item's parameter check names the `item`.
    "UNBOUND_PLACEHOLDER" UnboundPlaceholder {
        placeholder: String,
    } ? {
        item: String, rev: u64, op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64,
        segment: String, job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `DUPLICATE_PLACEHOLDER` (`ops`): a placeholder bound twice in one transaction.
    "DUPLICATE_PLACEHOLDER" DuplicatePlaceholder {
        placeholder: String,
    } ? {
        op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64, segment: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `DUPLICATE_ID`: an id that exists already (an entity, an allocated id), one a restore
    /// brings back twice, a key listed twice for a `path`, or a key or effect `item` holds.
    "DUPLICATE_ID" DuplicateId {
        id: String,
    } ? {
        path: String,
        item: String,
        op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64, segment: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `INVALID_ID`: an id without its kind's `prefix` (`ops`); in the server, an agent
    /// session id that is not a plain name (`sessionId`) or a blob reference that is not a
    /// BLAKE3 hex (`ref`).
    "INVALID_ID" InvalidId {} ? {
        id: String,
        prefix: String,
        session_id: String,
        #[serde(rename = "ref")]
        reference: String,
        op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64, segment: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `BINDINGS_MISMATCH` (`replay`): a record's bindings are not the ids its transaction
    /// allocates; both are maps keyed by placeholder (any JSON: a closed type cannot declare a
    /// map's keys).
    "BINDINGS_MISMATCH" BindingsMismatch {
        recorded: Value,
        allocated: Value,
    } ? { seq: u64, segment: String, job: String, asset: String, fix: String }
}

details_type! {
    /// `INVALID_PATCH` (`patch`): a patched state that is not a project: entity `id` of `kind` is
    /// `reason`.
    "INVALID_PATCH" InvalidPatch {
        kind: crate::patch::PatchKind,
        id: String,
        reason: String,
    } ? { job: String, asset: String, fix: String }
}

details_type! {
    /// `INVALID_NAME`: a branch or checkpoint name outside the rules (`kind`, `name`, `reason`),
    /// an empty project name (`field`, `input`), a device's or environment's name (`field`,
    /// `reason`).
    "INVALID_NAME" InvalidName {} ? {
        kind: String,
        name: String,
        reason: String,
        field: String,
        input: String,
        job: String, asset: String, fix: String,
    }
}

details_type! {
    /// `NOT_FOUND`: no such thing. For an entity, `kind` and `id`, with the ids of its kind
    /// (`alternatives`, the closest when there are more than `alternativesTotal` shows) and the
    /// whole tagged ids it may mean (`didYouMean`, `apply::hint_not_found` and `fin`'s
    /// `addr::not_found`); a pending tx's `placeholder` (null when it names none); a checkpoint's
    /// `name` on its `branch`, a merge's `id`; a recover `group`; a font face of an `asset`
    /// (`alternatives` its faces); a file's video track (`kind: videoTrack`, `asset`). In the
    /// server: a timeline among the `known` ones, a content pack's `name` (`available`), a format
    /// `template`, an agent session's node (`sessionId`, `fromNode`) or blob (`ref`), a
    /// workspace or ACL `path`, a device `id`, a media file's `target`. `fin`'s stale default
    /// branch names the `source` it came from, a flag's lookup the `field` (`fin`'s `addr`).
    /// An item's parameter check names the `item` whose asset ref names a missing asset.
    "NOT_FOUND" NotFoundDetails {} ? {
        kind: String,
        id: String,
        name: String,
        branch: String,
        group: String,
        asset: String,
        placeholder: String,
        template: String,
        path: String,
        alternatives: Vec<String>,
        alternatives_total: u64,
        did_you_mean: Vec<String>,
        available: Vec<String>,
        known: Vec<String>,
        session_id: String,
        from_node: String,
        #[serde(rename = "ref")]
        reference: String,
        target: NotFoundTarget,
        source: String,
        field: String,
        item: String,
        op_index: u64, base_rev: u64, tx_id: String, line: u64, seq: u64, segment: String,
        job: String, fix: String,
    }
}

/// The media file a `NOT_FOUND` names (the preview's `cap-urls`): a media job's file by its
/// `key` and `file`, or a project asset's original (`projectId`, `asset`, `branch`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct NotFoundTarget {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
}

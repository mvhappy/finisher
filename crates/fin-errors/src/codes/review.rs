//! The review feature's error codes (#323): seeded from the old exit tables, with the comments
//! they stood under there; details typed in Task 4e (the server's `reviews/` raises them all).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Class::*;
use crate::{Details, Entry};

const F: &str = "review";

pub const CODES: &[Entry] = &[
    // Reviews (5E Decision 26): no such item (or not in reach); a merge the decisions do not allow
    // (pending entries under `requireReview`, nothing accepted, a decision a drop record outdated).
    Entry::typed::<ReviewNotFound>(F, Validation),
    Entry::typed::<ReviewUndecided>(F, Validation),
    // Reviews (5E Decision 26): the snapshot moved since the view the decision was made on; the
    // merge has conflicts; the item is closed; 256 open items (or 1,000 comments).
    Entry::typed::<ReviewStale>(F, Conflict),
    Entry::typed::<ReviewHasConflicts>(F, Conflict),
    Entry::typed::<ReviewClosed>(F, Conflict),
    Entry::typed::<ReviewLimit>(F, Conflict),
    // A branch policy change waits for the project's writes in flight (5E Decision 18): try again.
    Entry::typed::<PolicyBusy>(F, Unavailable),
];

/// `REVIEW_NOT_FOUND`: the item's id as asked (`null` when the request named none that is text).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ReviewNotFound {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_id: Option<String>,
}

impl Details for ReviewNotFound {
    const CODE: &'static str = "REVIEW_NOT_FOUND";
}

/// `REVIEW_UNDECIDED`: the item, its count of undecided transactions, and `reason:
/// nothingAccepted` when none is accepted (`fin review merge` reads it for its fix).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ReviewUndecided {
    pub item_id: String,
    pub pending: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl Details for ReviewUndecided {
    const CODE: &'static str = "REVIEW_UNDECIDED";
}

/// `REVIEW_STALE`: a decision on an old view (`snapshot` the item's, `stale`, the `plan` it
/// lists now), or `reason`: `replan` (a planner's moving branch names `source` and `target`,
/// and the item only when it has one), `rewound`, `truncated`, `scopeChanged`,
/// `acceptedDropped` and `rejectedUndropped` (`txIds`), `dropUnknown` (`txId`).
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ReviewStale {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The item's snapshot (`{sourceSeq, targetSeq, …}`), `null` before its first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stale: Option<bool>,
    /// The review's plan as it stands (the `reviews` contract's `ReviewPlan`), or `null`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tx_ids: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tx_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
}

impl Details for ReviewStale {
    const CODE: &'static str = "REVIEW_STALE";
}

/// `REVIEW_HAS_CONFLICTS`: the item and the merge's `CONFLICT` `conflicts`, as the store made them.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ReviewHasConflicts {
    pub item_id: String,
    pub conflicts: Value,
}

impl Details for ReviewHasConflicts {
    const CODE: &'static str = "REVIEW_HAS_CONFLICTS";
}

/// `REVIEW_CLOSED`: the item and the state it is in.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ReviewClosed {
    pub item_id: String,
    pub state: String,
}

impl Details for ReviewClosed {
    const CODE: &'static str = "REVIEW_CLOSED";
}

/// `REVIEW_LIMIT`: a project's open items (`projectId`), or an item's comments (`itemId`,
/// `reason: comments`), and the `max`.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ReviewLimit {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_id: Option<String>,
    pub max: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl Details for ReviewLimit {
    const CODE: &'static str = "REVIEW_LIMIT";
}

/// `POLICY_BUSY`: the project whose writes did not finish, and how long the change waited.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PolicyBusy {
    pub project_id: String,
    pub waited_ms: u64,
}

impl Details for PolicyBusy {
    const CODE: &'static str = "POLICY_BUSY";
}

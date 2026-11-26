//! The `review` group's answers (arch D54 outputs, #325 Task 4a): the server's `review.*`
//! answers as [`super::review`] passes them on (`@finisher/contracts`, `review-rpcs.ts` and
//! `reviews.ts`), `review comment --at` adding `resolved`. A change list is `fin-store`'s
//! `ReviewPlan`; a merge stays `Value` (see [`MergeOutput`]).

use crate::registry_output::UnixMs;
use fin_store::wire::ReviewPlan;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `fin review request`: the review, `existing` when the pair already had an open one.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RequestOutput {
    pub review: ReviewItem,
    pub existing: bool,
}

/// `fin review ls`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LsOutput {
    pub reviews: Vec<ReviewItem>,
}

/// `fin review show`, `refresh` and `decide`: the review, its change list (`plan`), the
/// decisions and comments so far; `stale`: either head moved since the snapshot. `undropped`
/// (`decide` only): the drops its accepts cancelled.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ViewOutput {
    pub review: ReviewItem,
    pub stale: bool,
    #[serde(default)]
    pub plan: Option<ReviewPlan>,
    pub decisions: Vec<Decision>,
    pub comments: Vec<Comment>,
    #[serde(default)]
    pub undropped: Option<Vec<Undropped>>,
}

/// `fin review comment`; `resolved.at`: `--at` as the canonical rational.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CommentOutput {
    pub comment: Comment,
    #[serde(default)]
    pub resolved: Option<CommentResolved>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CommentResolved {
    pub at: String,
}

/// `fin review merge`: the review, the merge, whether the target
/// moved since the snapshot and whether the source was archived.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MergeOutput {
    pub review: ReviewItem,
    /// `fin-store`'s `MergeReport`; its `committed` records are stored types (#740).
    pub merge: fin_store::wire::MergeReport,
    pub target_moved: bool,
    pub archived: bool,
}

/// `fin review close`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CloseOutput {
    pub review: ReviewItem,
}

/// One review item (`ReviewItemSchema`). `kind`: `branchReview`, `mergeConflict`,
/// `pluginSuggestion`; `state`: `open`, `changesRequested`, `merged`, `rejected`, `dismissed`,
/// `superseded`; `source`/`target`: branch ids.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReviewItem {
    pub id: String,
    pub project_id: String,
    pub kind: String,
    pub state: String,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub snapshot: Option<Snapshot>,
    pub title: String,
    #[serde(default)]
    pub summary: Option<String>,
    pub requested_by: RequestedBy,
    pub created_at: UnixMs,
    pub updated_at: UnixMs,
    #[serde(default)]
    pub closed_at: Option<UnixMs>,
    #[serde(default)]
    pub closed_by: Option<String>,
    #[serde(default)]
    pub merge_id: Option<String>,
    pub rederived: bool,
    /// The conflicts or the plugin it is about, tagged by `kind` (#571).
    #[serde(default)]
    pub subject: Option<ReviewSubject>,
    #[serde(default)]
    pub author: Option<String>,
}

/// A review's subject on the wire (`ReviewSubjectSchema`): a `mergeConflict`'s conflicts
/// (`fin_core`'s `Conflict`s the merge reported) or a `pluginSuggestion`'s plugin.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ReviewSubject {
    Conflicts { conflicts: Vec<fin_core::Conflict> },
    Plugin { plugin_id: String },
}

/// The actor a call carried (`CallActorSchema`, #571): its kind, and an agent's session and
/// tool call.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReviewActor {
    pub kind: String,
    #[serde(default)]
    pub session: Option<String>,
    #[serde(default)]
    pub call: Option<String>,
}

/// The heads a change list was planned at; pass it back as `--expect`.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Snapshot {
    pub source_seq: u64,
    #[serde(default)]
    pub source_hash: Option<String>,
    pub target_seq: u64,
    #[serde(default)]
    pub target_hash: Option<String>,
    pub planned_at: UnixMs,
}

/// Who asked: the principal (`principalId`, `kind:id`) and the actor the call carried.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RequestedBy {
    pub principal_id: String,
    #[serde(default)]
    pub actor: Option<ReviewActor>,
}

/// A decision on one origin transaction (`accept` or `reject`).
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Decision {
    pub tx_id: String,
    pub decision: String,
    pub decided_by: String,
    #[serde(default)]
    pub reason: Option<String>,
    pub decided_at: UnixMs,
}

/// A comment; `at`: a rational time on the timeline.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Comment {
    pub id: String,
    pub item_id: String,
    /// The principal (`kind:id`).
    pub principal_id: String,
    #[serde(default)]
    pub actor: Option<ReviewActor>,
    pub body: String,
    #[serde(default)]
    pub at: Option<String>,
    #[serde(default)]
    pub tx_id: Option<String>,
    pub created_at: UnixMs,
}

/// A drop another principal made that an accept cancelled.
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Undropped {
    pub tx_id: String,
    pub drop_tx: String,
    pub dropped_by: String,
}

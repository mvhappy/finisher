//! What the pending queue reports of itself ([`crate::core::pending`]): each tx's row and
//! state, a proposal's answer, the sent tx's prediction, and the events since the last drain.

use std::collections::BTreeMap;

use fin_core::{CoreError, Project};
#[cfg(feature = "schema")]
use schemars::JsonSchema;
use serde::Serialize;

/// Where a pending transaction is.
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[cfg_attr(feature = "schema", schemars(rename = "PendingState"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Queued,
    Sent,
    SentUnpredicted,
}

impl State {
    /// The name `details` and the rows carry.
    pub(super) fn name(self) -> &'static str {
        match self {
            State::Queued => "queued",
            State::Sent => "sent",
            State::SentUnpredicted => "sentUnpredicted",
        }
    }
}

/// One row of [`Pending::rows`], in queue order.
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[cfg_attr(feature = "schema", schemars(rename = "PendingRow"))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub tx_id: String,
    pub state: State,
    pub args_hash: String,
    /// The committed rev when it was proposed.
    pub proposed_rev: u64,
}

/// What `propose` answers: the tx's id and its speculative bindings (placeholder to bare id;
/// none for a retried one not drawn now).
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[cfg_attr(feature = "schema", schemars(rename = "PendingProposed"))]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Proposed {
    pub tx_id: String,
    pub bindings: BTreeMap<String, String>,
}

/// The sent tx as the server's own rebase predicts it at the head: the state and its bindings
/// (the tx's own placeholders to the client's ids).
#[derive(Debug, Clone, Copy)]
pub struct SentPrediction<'a> {
    pub tx_id: &'a str,
    pub project: &'a Project,
    pub bindings: &'a BTreeMap<String, String>,
}

/// What happened since the last drain; an open union for its readers (arch D39).
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[cfg_attr(feature = "schema", schemars(rename = "PendingEvent"))]
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Event {
    /// The tx's own record arrived at `rev`; `bindings` are its real ids.
    Resolved {
        tx_id: String,
        rev: u64,
        bindings: BTreeMap<String, String>,
    },
    /// The committed state under the tx changed; it was recomputed (see `pending()`).
    Rebased { tx_id: String },
    /// The tx was removed: `error` is why. `because`, when present, is the tx the drop follows
    /// from: an earlier one dropped, withdrawn or refused (whose entities it names, or past
    /// whose removal it conflicts), or the answered sent one when the conflict (its first, the
    /// one the message names) names it (`againstTx`) or its entities, or, refused, is with the
    /// state with no record to blame; when its record binds no placeholder the tx names, or it
    /// holds the queue past the record window. Absent for a conflict with another author's
    /// record, or with the state at a committed head, and for the seen-rev judgment (#599).
    Dropped {
        tx_id: String,
        error: CoreError,
        #[serde(skip_serializing_if = "Option::is_none")]
        because: Option<String>,
    },
}

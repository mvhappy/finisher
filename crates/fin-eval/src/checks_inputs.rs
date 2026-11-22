//! The injected inputs of Decision 16: what a final snapshot does not hold, written by the
//! runner beside it. A `Project` stores no caption measurements and no history, so overflow is
//! checked against `layouts.json`, undo against `history.json`, and "nothing else changed"
//! against `setup.json`.
//!
//! - `setup.json` ([`SetupInput`]): the project right after setup, the txIds every setup line
//!   committed (the units at the setup head), and which of them the lines that carried
//!   `--label` committed (the runner strips the flag, which `fin` does not take, and records the
//!   txId the line committed).
//! - `layouts.json` ([`LayoutsInput`]): per caption item of the final snapshot, its layout at
//!   the block's midpoint with the task's pinned fonts (`eval.frame`'s caption plan:
//!   `layout`, or `null` with `unmeasured`).
//! - `history.json` ([`HistoryInput`]): `fin log --json` of the session branch, every page
//!   (`next` null). Its records are the summaries `fin log` prints; fields this crate does not
//!   read are accepted and ignored, so a newer `fin` stays readable.
//! - `replays.json` ([`ReplaysInput`]): per setup label a `matchesReplay` check names, the main
//!   branch of a scratch project on which the runner replayed the setup lines without that
//!   line: the state a session that took back exactly that edit ends in.

use std::collections::BTreeMap;

use fin_core::eval::Unmeasured;
use fin_core::{Project, TextLayout, Word as CaptionWord};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::words::Word;

/// `setup.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetupInput {
    /// The snapshot after the last setup line.
    pub snapshot: Project,
    /// Setup label → the txId that line committed.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub labels: BTreeMap<String, String>,
    /// Every txId the setup lines committed, oldest first: the units at the setup head, the
    /// ones `onlyUndone` protects.
    #[serde(default, rename = "txIds", skip_serializing_if = "Vec::is_empty")]
    pub tx_ids: Vec<String>,
}

/// One caption item's measurement: a layout, or `null` and why not.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BlockLayout {
    pub layout: Option<TextLayout>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unmeasured: Option<Unmeasured>,
}

/// `layouts.json`: caption item id → its measurement.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LayoutsInput {
    pub blocks: BTreeMap<String, BlockLayout>,
}

/// One record of `fin log --json` (`commands/log.rs` `summary`): `kind` is `edit`, `undo`,
/// `redo`, `revert`, `merge`, `cherryPick`, `checkpoint`, `branch`, `branchSet` or `drop`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HistoryRecord {
    pub rev: u64,
    pub tx_id: String,
    pub kind: String,
    /// An `undo`'s unit txIds, newest first, cut to 20.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub undoes: Vec<String>,
    /// The full count when `undoes` was cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undoes_total: Option<u64>,
    /// A `redo`'s undo record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redoes: Option<String>,
    /// A `revert`'s merge group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reverts: Option<String>,
}

/// `history.json`: `fin log --json` of the session branch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct HistoryInput {
    pub branch: String,
    /// Newest first, as `fin log` prints them.
    pub records: Vec<HistoryRecord>,
    /// `fin log`'s next-page command; anything but `null` means the history is incomplete.
    #[serde(default)]
    pub next: Value,
}

/// `replays.json`: setup label → the setup replayed without the line that carried it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReplaysInput {
    pub without: BTreeMap<String, Project>,
}

/// Everything a check may read. Only `snapshot` is always there; a predicate whose input is
/// `None` fails, naming it.
#[derive(Debug, Clone, Copy)]
pub struct Inputs<'a> {
    /// The final snapshot of the session branch.
    pub snapshot: &'a Project,
    pub setup: Option<&'a SetupInput>,
    pub words: Option<&'a [Word]>,
    pub layouts: Option<&'a LayoutsInput>,
    pub history: Option<&'a HistoryInput>,
    pub replays: Option<&'a ReplaysInput>,
}

impl<'a> Inputs<'a> {
    /// Only the snapshot.
    pub fn snapshot(snapshot: &'a Project) -> Self {
        Inputs {
            snapshot,
            setup: None,
            words: None,
            layouts: None,
            history: None,
            replays: None,
        }
    }
}

/// A caption's shown text: its shown words joined by one space.
pub(crate) fn caption_text(words: &[CaptionWord]) -> String {
    words
        .iter()
        .map(|w| w.text.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

//! Pure workflow model (fc §3.9; plan 8L Decisions 9–10): typed id output kinds and the closed
//! JSON expression form with its pure evaluator. No I/O.

pub mod expr;
pub mod steps;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The typed id kind a workflow step output may carry (fc §3.9, plan 8L Decision 10): only
/// server-resolved ids flow between steps, never free text or arbitrary plugin data.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum OutputIdKind {
    Branch,
    Item,
    Asset,
    Job,
}

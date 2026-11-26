//! The `present` mark (#639, owner decision 2026-11-26): what a merge left out as already
//! present, written by the merge as one or more records on its target.
//!
//! A merge leaves a source record out when the target's own records hold its file facts
//! (`history::same_file`), and excludes the undos, redos and reverts tied to such a record.
//! Nothing copies them, so without a record of the decision the source would stay "left to
//! merge" for good. The mark names their source txIds (as a `merge` copy names its `origin`);
//! the derived merged state and later merges read them as present, and the mark counts as a
//! merge of `from` into its branch.
//!
//! It is the one record format step after U2 stage 2's one format: format 5
//! ([`PRESENT_FORMAT`]), so a segment holding one is format 5 and an older reader stops there
//! with "update needed" (arch D39, a breaking step) instead of deriving a merged state without
//! it.

use super::{Link, invalid_format};
use crate::error::CoreError;

/// The record format (and min reader) of a `present` record.
pub const PRESENT_FORMAT: u32 = 5;

/// The most txIds one `present` record names; a merge that leaves out more writes several.
pub const MAX_PRESENT_IDS: usize = 4_096;

impl Link {
    /// The `present` links of merge group `merge_id` from `from` naming `ids`: sorted and
    /// deduplicated, at most [`MAX_PRESENT_IDS`] each, in order. None for no ids. `source_at`
    /// is left for the writer to stamp, as on a `merge` copy.
    pub fn present_marks(merge_id: &str, from: &str, mut ids: Vec<String>) -> Vec<Link> {
        ids.sort();
        ids.dedup();
        ids.chunks(MAX_PRESENT_IDS)
            .map(|c| Link::Present {
                merge_id: merge_id.to_string(),
                from: from.to_string(),
                present: c.to_vec(),
                source_at: None,
            })
            .collect()
    }
}

/// A stored `present` record's list as [`Link::present_marks`] writes it: non-empty, sorted
/// and deduplicated, at most [`MAX_PRESENT_IDS`]. `INVALID_FORMAT` otherwise.
pub(super) fn check_list(ids: &[String]) -> Result<(), CoreError> {
    let bad = |why: &str| Err(invalid_format("record", format!("a present record {why}")));
    if ids.is_empty() {
        return bad("names no transaction");
    }
    if !ids.windows(2).all(|w| w[0] < w[1]) {
        return bad("has a list that is not sorted and deduplicated");
    }
    if ids.len() > MAX_PRESENT_IDS {
        return bad(&format!("names more than {MAX_PRESENT_IDS} transactions"));
    }
    Ok(())
}

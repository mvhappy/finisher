//! [`Store::seen_summary`] (arch D41, #303; plan `2026-11-23-arch-seen-rev.md` Task 4): what other
//! authors committed on a branch's lineage in a window `(from, upTo]`, for `branch.seen`. An
//! agent's read cursor moves only through a window whose every record of another author was
//! delivered, so the answer lists them oldest first, at most [`SEEN_NOTICES_MAX`], and says how
//! many more there are.
//!
//! The query is bounded whatever the window's size: rows are read [`ROWS_PER_READ`] at a time,
//! each row's author is read from its bytes alone (`intent.author`, nothing else decoded), and
//! only the listed records are decoded in full (with their diff, a pending one filled first).

use fin_core::CommittedTx;
use serde::{Deserialize, Serialize};

use crate::{Generation, Store, StoreError, branch, branch_not_found, db, history};

/// The notices one summary lists at most; the rest are counted in [`SeenSummary::more`].
pub const SEEN_NOTICES_MAX: usize = 20;
/// The entity ids one notice names at most; [`SeenNotice::ids_total`] counts them all.
pub const SEEN_IDS_MAX: usize = 16;
/// The raw rows read at a time while scanning a window for other authors.
const ROWS_PER_READ: u64 = 256;

/// One record of another author: its rev, author and txId, and the first entity ids its diff
/// changed (in diff order, each once; `fin log <txId>` shows the rest).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeenNotice {
    pub rev: u64,
    pub author: String,
    pub tx_id: String,
    pub ids: Vec<String>,
    pub ids_total: u64,
}

/// The other authors' records in `(from, through]` and the branch's head and generation, read
/// together. `through` is the window's end when `more` is 0, else the rev of the last listed
/// notice: every other author's record up to it is listed.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeenSummary {
    pub head: u64,
    pub generation: Generation,
    pub through: u64,
    pub others: Vec<SeenNotice>,
    pub more: u64,
}

/// The author of a stored record, read without decoding the rest of it.
#[derive(Deserialize)]
struct AuthorOnly {
    intent: IntentAuthor,
}

#[derive(Deserialize)]
struct IntentAuthor {
    author: String,
}

#[cfg(test)]
thread_local! {
    /// Records decoded in full by this thread's summaries (`summary_query_is_bounded`).
    pub(super) static DECODED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

fn decoded(n: u64) {
    #[cfg(test)]
    DECODED.with(|d| d.set(d.get() + n));
    #[cfg(not(test))]
    let _ = n;
}

/// `intent.author` of the row's record; a record whose bytes do not hold one there is decoded
/// in full (and upcast), so an older shape is read as the store reads it.
fn author_of(seq: u64, bytes: &[u8]) -> Result<String, StoreError> {
    if let Ok(a) = serde_json::from_slice::<AuthorOnly>(bytes) {
        return Ok(a.intent.author);
    }
    decoded(1);
    Ok(db::parse_record(Some(seq), bytes)?.intent.author)
}

fn notice(c: CommittedTx) -> SeenNotice {
    let mut ids: Vec<String> = Vec::new();
    for change in &c.diff.changes {
        if !ids.contains(&change.id) {
            ids.push(change.id.clone());
        }
    }
    let ids_total = ids.len() as u64;
    ids.truncate(SEEN_IDS_MAX);
    SeenNotice {
        rev: c.rev,
        author: c.tx.author,
        tx_id: c.tx.tx_id,
        ids,
        ids_total,
    }
}

impl Store {
    /// The records of authors other than `reader` on `branch` (a reference) with
    /// `from < rev <= min(up_to, head)`, oldest first, at most [`SEEN_NOTICES_MAX`] (module
    /// docs), with the head and the generation read together. The caller refuses an `up_to`
    /// above `head`. Below the fork the records are the ancestors'.
    pub fn seen_summary(
        &self,
        branch: &str,
        from: u64,
        up_to: u64,
        reader: &str,
    ) -> Result<SeenSummary, StoreError> {
        let txn = self.conn.unchecked_transaction()?;
        let id = self.resolve_branch(branch)?;
        if db::latest_rev(&self.conn, &id)?.is_none() {
            return Err(branch_not_found(branch).into());
        }
        let head = self.head_of(&id);
        let generation = history::generation(&txn, &id)?;
        let end = up_to.min(head);
        let (mut listed, mut more, mut at) = (Vec::new(), 0u64, from);
        while at < end {
            let hi = at.saturating_add(ROWS_PER_READ).min(end);
            for (_, (seq, _, bytes)) in branch::lineage::rows_between(&self.conn, &id, at, hi)? {
                if author_of(seq, &bytes)? == reader {
                    continue;
                }
                if listed.len() < SEEN_NOTICES_MAX {
                    listed.push(seq);
                } else {
                    more += 1;
                }
            }
            at = hi;
        }
        let mut others = Vec::with_capacity(listed.len());
        for rev in &listed {
            let records = branch::lineage::records_between(&self.conn, &id, rev - 1, *rev)?;
            decoded(records.len() as u64);
            others.extend(records.into_iter().map(|s| notice(s.into_committed())));
        }
        let through = match listed.last() {
            Some(last) if more > 0 => *last,
            _ => end,
        };
        txn.commit()?;
        Ok(SeenSummary {
            head,
            generation,
            through,
            others,
            more,
        })
    }
}

#[cfg(test)]
#[path = "seen_tests.rs"]
mod tests;

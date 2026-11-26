//! [`Store::seen_summary`] (arch D41, #303; plan `2026-11-23-arch-seen-rev.md` Task 4): what other
//! authors committed on a branch's lineage in a window `(from, upTo]`, for `branch.seen`. An
//! agent's read cursor moves only through a window whose every record of another author (and
//! every merge or cherry-pick copy of the reader's own, #746) was delivered, so the answer lists
//! them oldest first, at most [`SEEN_NOTICES_MAX`], and says how many more there are.
//!
//! The query is bounded whatever the window's size: at most [`SEEN_SCAN_MAX`] revs past `from`
//! are scanned per call (#634; a longer window is read in parts: `through` stops where the scan
//! did), rows are read [`ROWS_PER_READ`] at a time, each row's author is read from its bytes
//! alone (`intent.author`, nothing else decoded), and only the listed records are decoded in
//! full (with their diff, a pending one filled first).

use fin_core::CommittedTx;
use fin_core::record::RecordKind;
use serde::{Deserialize, Serialize};

use crate::{Generation, Store, StoreError, branch, branch_not_found, db, history};

/// The notices one summary lists at most; the rest are counted in [`SeenSummary::more`].
pub const SEEN_NOTICES_MAX: usize = 20;
/// The entity ids one notice names at most; [`SeenNotice::ids_total`] counts them all.
pub const SEEN_IDS_MAX: usize = 16;
/// The raw rows read at a time while scanning a window for other authors.
const ROWS_PER_READ: u64 = 256;
/// The revs one summary scans at most past its `from` (#634): the write window's own bound
/// ([`fin_core::rebase::SEEN_WINDOW_MAX`], #609), so one call's work on the engine thread is
/// bounded like one judged write's, whatever cursor (or `from: 0`) it is asked from. A cursor
/// further behind than that cannot be judged anyway (`SEEN_TOO_OLD`); it catches up one part
/// per read and ack.
pub const SEEN_SCAN_MAX: u64 = fin_core::rebase::SEEN_WINDOW_MAX as u64;

/// One listed record (another author's, or a copy of the reader's own): its rev, author and
/// txId, and the first entity ids its diff changed (in diff order, each once; `fin log <txId>`
/// shows the rest).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeenNotice {
    pub rev: u64,
    pub author: String,
    pub tx_id: String,
    pub ids: Vec<String>,
    pub ids_total: u64,
}

/// The listed records in `(from, through]` (other authors', and the reader's own copies) and the
/// branch's head and generation, read together. `through` is the window's end when `more` is 0,
/// else the rev of the last listed notice: every such record up to it is listed.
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
    #[serde(default)]
    kind: Option<RecordKind>,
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

#[cfg(test)]
thread_local! {
    /// Raw rows this thread's summaries scanned (`a_long_window_is_read_in_parts`).
    pub(super) static SCANNED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

fn decoded(n: u64) {
    #[cfg(test)]
    DECODED.with(|d| d.set(d.get() + n));
    #[cfg(not(test))]
    let _ = n;
}

fn scanned(n: usize) {
    #[cfg(test)]
    SCANNED.with(|d| d.set(d.get() + n as u64));
    #[cfg(not(test))]
    let _ = n;
}

/// Whether a reader's summary lists a stored record: another author's (never a `branch` or
/// `branchSet` record, metadata for every author), or a merge or cherry-pick copy of the
/// reader's own, whose content another author wrote and which the judge
/// compares like theirs (#746). `intent.author` and `kind` are read from the bytes alone; a
/// record whose bytes do not hold them there is decoded in full (and upcast), so an older shape
/// is read as the store reads it.
fn listed_for(seq: u64, bytes: &[u8], reader: &str) -> Result<bool, StoreError> {
    let (author, kind) = match serde_json::from_slice::<AuthorOnly>(bytes) {
        Ok(a) => (a.intent.author, a.kind),
        Err(_) => {
            decoded(1);
            let r = db::parse_record(Some(seq), bytes)?;
            (r.intent.author, Some(r.kind))
        }
    };
    // A `branch` or `branchSet` record is metadata with no ops, a frame for every author
    // (spec 4 §4.9.2 "Seen-rev"): never a notice, whoever wrote it.
    if matches!(kind, Some(RecordKind::Branch | RecordKind::BranchSet)) {
        return Ok(false);
    }
    Ok(author != reader || matches!(kind, Some(RecordKind::Merge | RecordKind::CherryPick)))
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
    /// The records of authors other than `reader`, and `reader`'s merge and cherry-pick copies,
    /// on `branch` (a reference) with
    /// `from < rev <= min(up_to, head, from + SEEN_SCAN_MAX)`, oldest first, at most
    /// [`SEEN_NOTICES_MAX`] (module docs), with the head and the generation read together.
    /// `through` below `min(up_to, head)` means the rest is for the next read. The caller
    /// refuses an `up_to` above `head`. Below the fork the records are the ancestors'.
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
        let end = up_to.min(head).min(from.saturating_add(SEEN_SCAN_MAX));
        let (mut listed, mut more, mut at) = (Vec::new(), 0u64, from);
        while at < end {
            let hi = at.saturating_add(ROWS_PER_READ).min(end);
            let rows = branch::lineage::rows_between(&self.conn, &id, at, hi)?;
            scanned(rows.len());
            for (_, (seq, _, bytes)) in rows {
                if !listed_for(seq, &bytes, reader)? {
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

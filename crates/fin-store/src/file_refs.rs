//! Which content digests the log names (#363): what a sweep of server-made, content-named files
//! in the project folder (`assets/matte-<blake3>.mp4`) needs before it removes one.
//!
//! - [`Store::sweep_doubts`]: why this database may not hold the whole log. Empty means it
//!   does; anything else keeps every file.
//! - [`Store::log_mentions`]: which of some digests occur in any record this database holds:
//!   every row of `txs` (every branch, archived ones included, undone records included: an
//!   undo or redo is a record of its own) and every row of `quarantine` (a rewind moves the
//!   rows it takes out of `txs` there, `import::rewind`, `import::apply`).
//!
//! A digest is matched, not a path: `asset.add`, `asset.update` and inverse ops all carry
//! paths, in any form (absolute, `./assets/…`, another case). Matching is ASCII
//! case-insensitive on the record's bytes; a record holding a `\u` escape is also parsed and
//! every string in it (keys too) matched, so an escaped digest is found. A record holding a
//! `\u` escape that does not parse is counted in [`LogMentions::unparsed`] (a doubt).
//!
//! # The sole-writer proof (`otherWriter`)
//!
//! Records this database never saw could name a file: another server's, written to the folder
//! but not imported here. The status lists catch what the folder shows now; the proof catches
//! what it showed before:
//! - `meta` `segmentWriters` (the writers of every segment imported) is a subset of this
//!   server's ids (`serverIds` and the current one);
//! - `meta` `soleWriterEpoch` equals the epoch of the lease held now. Every acquisition
//!   extends it ([`note_acquired`]) only when no other writer shows (the ordering rule's
//!   `wait` is false), the stored epoch is the last one, and every epoch the acquisition
//!   skipped is a claim of this server (a leftover claim of its own, owner decision
//!   2026-11-24). An acquisition that does not extend it writes `broken`, for good: its own
//!   claim would otherwise let the next lone acquisition skip over it. A database without the
//!   key starts the chain at its first acquisition if that has no other writer and
//!   `segmentWriters` names no other server; otherwise that first acquisition breaks it.

use std::collections::{BTreeSet, HashSet};

use rusqlite::Connection;
use serde_json::Value;

use crate::compact::CompactionStatus;
use crate::db::{meta, set_meta};
use crate::lease::Previous;
use crate::{Store, StoreError};

/// The `meta` key of the sole-writer chain (module docs).
pub(crate) const SOLE_WRITER_EPOCH: &str = "soleWriterEpoch";

/// [`SOLE_WRITER_EPOCH`]'s value once the chain is broken: never extended again.
const BROKEN: &str = "broken";

/// A content digest's length in hex digits (BLAKE3).
const DIGEST_HEX: usize = 64;

/// What [`Store::log_mentions`] found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LogMentions {
    /// The needles (lower case) some record names.
    pub mentioned: BTreeSet<String>,
    /// Rows of `txs` read.
    pub records: u64,
    /// Rows of `quarantine` read.
    pub quarantined: u64,
    /// Records holding a `\u` escape that did not parse: a doubt (`unparsedRecord`).
    pub unparsed: u64,
}

impl Store {
    /// Why this database may not hold the whole log (module docs), as codes; empty: it does.
    /// Runs a full lease check (folder I/O).
    pub fn sweep_doubts(&mut self) -> Result<Vec<&'static str>, StoreError> {
        let mut doubts = Vec::new();
        let status = self.status();
        if status.read_only.is_some() {
            doubts.push("readOnly");
        }
        let epoch = self.export.lease.check().ok();
        if epoch.is_none() {
            doubts.push("leaseCheck");
        }
        if status.import_error.is_some() {
            doubts.push("importError");
        }
        for (list, code) in [
            (&status.waiting, "segmentsWaiting"),
            (&status.pending, "segmentsPending"),
            (&status.unknown_branches, "unknownBranches"),
            (&status.foreign, "foreignFiles"),
        ] {
            if !list.is_empty() {
                doubts.push(code);
            }
        }
        if self.follow.arriving() {
            doubts.push("arriving");
        }
        if status.warnings.iter().any(|w| w.code == "SEGMENTS_MISSING") {
            doubts.push("segmentsMissing");
        }
        if compaction_doubt(&status.compaction) {
            doubts.push("compaction");
        }
        if salvage_incomplete(&self.conn)? {
            doubts.push("salvageIncomplete");
        }
        if log_gap(&self.conn)? {
            doubts.push("logGap");
        }
        if !sole_writer(&self.conn, &self.server_id, epoch)? {
            doubts.push("otherWriter");
        }
        Ok(doubts)
    }

    /// Which of `needles` (hex digests, any case) occur in a record this database holds
    /// (module docs). Any database error fails the call.
    pub fn log_mentions(&self, needles: &[String]) -> Result<LogMentions, StoreError> {
        let wanted: HashSet<String> = needles.iter().map(|n| n.to_ascii_lowercase()).collect();
        let mut out = LogMentions::default();
        // One read transaction: both tables as of one moment.
        let txn = self.conn.unchecked_transaction()?;
        for (table, count) in [
            ("txs", &mut out.records),
            ("quarantine", &mut out.quarantined),
        ] {
            let mut stmt = txn.prepare(&format!("SELECT record_bytes FROM {table}"))?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                *count += 1;
                let bytes: Vec<u8> = row.get(0)?;
                if !scan_record(&bytes, &wanted, &mut out.mentioned) {
                    out.unparsed += 1;
                }
            }
        }
        txn.finish()?;
        Ok(out)
    }

    /// [`crate::lease::Lease::check`], the full check before a folder delete: the epoch, if
    /// this server holds the lease right now.
    pub fn full_lease_check(&self) -> Result<u64, StoreError> {
        Ok(self.export.lease.check()?)
    }
}

/// Whether a compaction leaves a doubt (owner choice O3(a): only one unfinished or abandoned,
/// that is any manifest still listed). The one place that decides it: O3(b), any pack, goes
/// here.
fn compaction_doubt(c: &CompactionStatus) -> bool {
    !c.pending.is_empty()
}

/// Adds every needle `bytes` names to `found`; `false` when it holds a `\u` escape and does
/// not parse.
fn scan_record(bytes: &[u8], wanted: &HashSet<String>, found: &mut BTreeSet<String>) -> bool {
    scan_text(&bytes.to_ascii_lowercase(), wanted, found);
    if !bytes.windows(2).any(|w| w == b"\\u") {
        return true;
    }
    match serde_json::from_slice::<Value>(bytes) {
        Ok(v) => {
            scan_value(&v, wanted, found);
            true
        }
        Err(_) => false,
    }
}

fn scan_value(v: &Value, wanted: &HashSet<String>, found: &mut BTreeSet<String>) {
    match v {
        Value::String(s) => scan_text(s.to_ascii_lowercase().as_bytes(), wanted, found),
        Value::Array(a) => a.iter().for_each(|v| scan_value(v, wanted, found)),
        Value::Object(o) => {
            for (k, v) in o {
                scan_text(k.to_ascii_lowercase().as_bytes(), wanted, found);
                scan_value(v, wanted, found);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

/// Every needle among the 64-digit windows of `lower`'s runs of hex digits (lower case).
fn scan_text(lower: &[u8], wanted: &HashSet<String>, found: &mut BTreeSet<String>) {
    for run in lower.split(|b| !b.is_ascii_hexdigit()) {
        if run.len() < DIGEST_HEX {
            continue;
        }
        for w in run.windows(DIGEST_HEX) {
            // Hex digits are ASCII.
            if let Ok(s) = std::str::from_utf8(w)
                && wanted.contains(s)
            {
                found.insert(s.to_string());
            }
        }
    }
}

/// Whether some branch's records in `txs` are not contiguous from its start (`fork_seq + 1`)
/// to its head, or `txs` holds rows of a branch the index does not know.
fn log_gap(conn: &Connection) -> Result<bool, StoreError> {
    let orphan: i64 = conn.query_row(
        "SELECT COUNT(*) FROM txs WHERE branch NOT IN (SELECT id FROM branches)",
        [],
        |r| r.get(0),
    )?;
    if orphan > 0 {
        return Ok(true);
    }
    let mut stmt = conn.prepare("SELECT id, fork_seq FROM branches")?;
    let branches: Vec<(String, i64)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    for (id, fork) in branches {
        let (count, min): (i64, Option<i64>) = conn.query_row(
            "SELECT COUNT(*), MIN(seq) FROM txs WHERE branch = ?1",
            [&id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let head =
            i64::try_from(crate::db::latest_rev(conn, &id)?.unwrap_or(0)).unwrap_or(i64::MAX);
        let start = fork + 1;
        let contiguous = count == head - fork && (count == 0 || min == Some(start));
        if !contiguous {
            return Ok(true);
        }
    }
    Ok(false)
}

/// This server's ids: `serverIds` and `current`.
fn own_ids(conn: &Connection, current: &str) -> Result<BTreeSet<String>, StoreError> {
    let mut ids: BTreeSet<String> = crate::history::server_ids(conn)?.into_iter().collect();
    ids.insert(current.to_string());
    Ok(ids)
}

/// `segmentWriters` names no other server. A value that does not parse names one.
fn no_foreign_writer(conn: &Connection, current: &str) -> Result<bool, StoreError> {
    let own = own_ids(conn, current)?;
    let Some(raw) = meta(conn, "segmentWriters")? else {
        return Ok(true);
    };
    Ok(serde_json::from_str::<Vec<String>>(&raw)
        .is_ok_and(|writers| writers.iter().all(|w| own.contains(w))))
}

/// `meta` `salvageIncomplete` lists a salvage (acknowledged or not), or does not parse.
fn salvage_incomplete(conn: &Connection) -> Result<bool, StoreError> {
    Ok(meta(conn, "salvageIncomplete")?.is_some_and(|raw| {
        serde_json::from_str::<Vec<Value>>(&raw).map_or(true, |v| !v.is_empty())
    }))
}

/// The sole-writer proof (module docs) at `epoch`, the lease held now (`None`: not held).
fn sole_writer(conn: &Connection, current: &str, epoch: Option<u64>) -> Result<bool, StoreError> {
    let Some(epoch) = epoch else {
        return Ok(false);
    };
    let stored = meta(conn, SOLE_WRITER_EPOCH)?.and_then(|v| v.parse::<u64>().ok());
    Ok(stored == Some(epoch) && no_foreign_writer(conn, current)?)
}

/// Extends (or starts) the sole-writer chain at an acquisition of `epoch` (module docs).
/// `wait`: the ordering rule found another writer. An acquisition that does not extend it
/// breaks it for good ([`BROKEN`]): the epochs it skipped hold this server's own claim, which
/// the next acquisition would otherwise count as a lone one of its own. A database that
/// cannot say breaks it too.
pub(crate) fn note_acquired(
    conn: &Connection,
    current: &str,
    previous: &Previous,
    epoch: u64,
    wait: bool,
) {
    let extend = || -> Result<bool, StoreError> {
        if wait || !no_foreign_writer(conn, current)? {
            return Ok(false);
        }
        let Some(stored) = meta(conn, SOLE_WRITER_EPOCH)? else {
            return Ok(true); // the chain starts here
        };
        let Ok(stored) = stored.parse::<u64>() else {
            return Ok(false);
        };
        Ok(chain_extends(previous, current, stored, epoch))
    };
    let value = if extend().unwrap_or(false) {
        epoch.to_string()
    } else {
        BROKEN.to_string()
    };
    // A failed write of the new epoch leaves the old one: the proof fails for this lease, and
    // the next lone acquisition extends over our own claim at it, which no other server could
    // have held. A failed write of `BROKEN` is the residual: a database that cannot write.
    let _ = set_meta(conn, SOLE_WRITER_EPOCH, &value);
}

/// Whether an acquisition of `epoch` follows `stored` with no other server in between: every
/// skipped epoch (`stored < e < epoch`) is a claim of `current`'s.
fn chain_extends(previous: &Previous, current: &str, stored: u64, epoch: u64) -> bool {
    epoch > stored
        && (stored + 1..epoch).all(|e| {
            previous
                .claims
                .iter()
                .any(|(c, owner)| *c == e && owner.as_deref() == Some(current))
        })
}

#[cfg(test)]
#[path = "file_refs_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "file_refs_chain_tests.rs"]
mod chain_tests;

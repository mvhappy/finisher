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
//!   claim would otherwise let the next lone acquisition skip over it; the break is also kept
//!   in memory for the process, keyed by the project id, so a failed write of it still
//!   refuses after a close and reopen.
//! - Where the chain starts (any doubt keeps the file): a database this server creates for a
//!   new project in a fresh folder holds `0` ([`start_chain`]), which its first acquisition
//!   extends. A database
//!   without the key starts it only on storage that cannot hold another machine's unseen
//!   writes (a local folder: not a sync folder or network share), at a first acquisition with
//!   no other writer and no other server in `segmentWriters`; elsewhere it stays unstarted
//!   (a matte synced ahead of the segment naming it is never an orphan).
//! - Storage: on anything but local storage (in use and detected, no override warning) the
//!   sweep has a doubt of its own (`storageNotLocal`), whatever the chain says: a chain started
//!   at create, or while the folder was local, could extend while another machine's claim and
//!   segment lag behind its matte. The sweep lifts it only for the files this server placed
//!   (`placed_mattes.rs`, owner decision 2026-11-26).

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
        // The sweep deletes from the folder: a write under `main`'s lease, taken for it
        // (spec 4 §4.9.3 "Acquisition on demand"), and judged after the pass that lifts the
        // block the acquisition armed.
        self.acquire_lifting(&[crate::MAIN.to_string()], false)?;
        let status = self.status();
        if self.main_read_only().is_some() {
            doubts.push("readOnly");
        }
        let epoch = self.export.leases.check(crate::MAIN).ok();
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
        if !self.storage_is_local() {
            doubts.push("storageNotLocal");
        }
        // Another server's lease record of any branch (spec 4 §4.9.3: it may write a branch
        // without `main`'s lease, so `main`'s chain cannot see it).
        let own = crate::lease::names::own_id(&self.project_id, &self.server_id);
        let dot = self.project_dir.join(".finisher");
        if self.chain_broken()
            || !sole_writer(&self.conn, &self.server_id, epoch)?
            || crate::lease::tops::another_holder(&dot, &own)
        {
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

    /// [`crate::lease::authority::HeldLease::check`], the full check before a folder delete: the epoch, if
    /// this server holds the lease right now.
    pub fn full_lease_check(&self) -> Result<u64, StoreError> {
        Ok(self.export.leases.check(crate::MAIN)?)
    }

    /// [`note_acquired`] for this store's acquisition of `epoch`.
    /// A break is kept in memory too, for this project in the whole process
    /// ([`BROKEN_CHAINS`]): a failed write of `broken` still refuses the sweep, and extends no
    /// later acquisition, also after a close and reopen.
    pub(crate) fn note_acquired(&mut self, previous: &Previous, epoch: u64, wait: bool) {
        let may_start = self.storage_is_local();
        let wait = wait || self.chain_broken();
        let noted = note_acquired(
            &self.conn,
            &self.server_id,
            previous,
            epoch,
            wait,
            may_start,
        );
        if noted == Noted::Broken {
            broken_chains().insert(self.project_id.clone());
        }
    }

    /// Whether this project's chain broke in this process ([`BROKEN_CHAINS`]).
    fn chain_broken(&self) -> bool {
        broken_chains().contains(&self.project_id)
    }

    /// Whether this project's storage cannot hold another machine's unseen writes: a local
    /// folder (detected and in use), not a sync folder or network share, nor a sync kind an
    /// override weakened. Where the chain may start; elsewhere every sweep has a doubt
    /// (`storageNotLocal`): a matte synced ahead of the segment naming it is never an orphan,
    /// whatever the chain says.
    fn storage_is_local(&self) -> bool {
        use crate::storage_kind::StorageKind::Local;
        self.folder.kind() == Local
            && self.storage_kind() == Local
            && self.storage_warning.is_none()
    }
}

/// The projects (by id) whose sole-writer chain broke in this process, written or not: a
/// [`Store`] closed and reopened here still knows the break (#363). Keyed by the project, not
/// the database: a break by any server data dir of this process refuses them all (any doubt
/// keeps the file), and no path spelling or I/O decides it.
static BROKEN_CHAINS: std::sync::LazyLock<std::sync::Mutex<HashSet<String>>> =
    std::sync::LazyLock::new(Default::default);

fn broken_chains() -> std::sync::MutexGuard<'static, HashSet<String>> {
    // A poisoned set still holds every break recorded.
    BROKEN_CHAINS.lock().unwrap_or_else(|e| e.into_inner())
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

/// What an acquisition did to the sole-writer chain ([`note_acquired`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Noted {
    Extended,
    /// No chain, and this storage may not start one: it stays unstarted.
    Unstarted,
    /// Broken for good (written or not).
    Broken,
}

/// Extends (or starts) the sole-writer chain at an acquisition of `epoch` (module docs).
/// `wait`: the ordering rule found another writer. An acquisition that does not extend it
/// breaks it for good ([`BROKEN`]): the epochs it skipped hold this server's own claim, which
/// the next acquisition would otherwise count as a lone one of its own. A database that
/// cannot say breaks it too. `may_start`: a database without the key may start the chain
/// here (its storage cannot hold another machine's unseen writes); otherwise it stays
/// unstarted.
pub(crate) fn note_acquired(
    conn: &Connection,
    current: &str,
    previous: &Previous,
    epoch: u64,
    wait: bool,
    may_start: bool,
) -> Noted {
    let decide = || -> Result<Noted, StoreError> {
        if wait || !no_foreign_writer(conn, current)? {
            return Ok(Noted::Broken);
        }
        let Some(stored) = meta(conn, SOLE_WRITER_EPOCH)? else {
            // The chain starts here, or stays unstarted.
            return Ok(if may_start {
                Noted::Extended
            } else {
                Noted::Unstarted
            });
        };
        let extends = stored
            .parse::<u64>()
            .is_ok_and(|stored| chain_extends(previous, current, stored, epoch));
        Ok(if extends {
            Noted::Extended
        } else {
            Noted::Broken
        })
    };
    let noted = decide().unwrap_or(Noted::Broken);
    let value = match noted {
        Noted::Extended => epoch.to_string(),
        Noted::Unstarted => return noted,
        Noted::Broken => BROKEN.to_string(),
    };
    // A failed write of the new epoch leaves the old one: the proof fails for this lease, and
    // the next lone acquisition extends over our own claim at it, which no other server could
    // have held. A failed write of `BROKEN` leaves the old epoch too, which a later lone
    // acquisition could extend over a claim that saw another writer: the store keeps the break
    // in memory for the rest of the process ([`Store::note_acquired`]), across reopens; a
    // later process does not know it (logged).
    if let Err(e) = set_meta(conn, SOLE_WRITER_EPOCH, &value) {
        eprintln!("finisher: could not record the sole-writer chain as {value}: {e}");
    }
    noted
}

/// Starts the chain of a database this server creates for a new project in a fresh folder
/// (`create`): `0`, which its first acquisition (epoch 1) extends on any storage.
pub(crate) fn start_chain(conn: &Connection) -> Result<(), StoreError> {
    set_meta(conn, SOLE_WRITER_EPOCH, "0")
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

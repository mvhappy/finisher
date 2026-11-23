//! The partial mark (arch D39, plan arch-schema9 Task 3): where a branch's state stopped being
//! all of its history.
//!
//! A record one model version up whose floor this code meets is read tolerantly
//! (`fin_core::upgrade::read_record`): what it knows applies, the rest is skipped. A branch
//! whose lineage holds such a record that left anything out (or a DB snapshot that dropped
//! something, `fin_core::upgrade::read_snapshot`) is **partial** from that seq:
//!
//! - reads, follow, `tx.get`, history and the streams keep working on the state it could
//!   build;
//! - every write to it is `NEWER_FORMAT` `{class: "additive", sinceSeq, schemaVersion,
//!   supported}` (owner decision 2026-11-23: older code writes at its own version only while
//!   it has understood every record);
//! - nothing state-derived is written at or after `sinceSeq`: no DB snapshot row, no `.fsnap`.
//!   Stored record bytes are never re-encoded, so nothing it did not know is lost.
//!
//! The mark is derived, never stored ([`mark`]): from the lineage's rows above this model
//! version, replayed from the state before the first of them (a record whose read or replay
//! left anything out: an op that did not decode, a key nobody read, an op that did not apply),
//! from its snapshot rows at a newer version that dropped something, and from a fork snapshot
//! taken from a partial parent ([`PARTIAL_KEY`]: a branch needs a snapshot at its fork, so
//! that one is written, and says so; a reader that supports the version it names rebuilds
//! the fork state from the parent instead). A cached head keeps it and recomputes it whenever
//! another connection changed the database; a head that is partial then, or was, is loaded
//! again, since its state is the one the snapshot it started from gave (`crate::heads::refresh`).

use fin_core::upgrade::{Partial, read_snapshot};
use fin_core::{CoreError, SCHEMA_VERSION};
use rusqlite::{Connection, params};
use serde_json::json;

use crate::branch::lineage::{self, lineage};
use crate::db::{self, to_i64, to_u64};
use crate::{Store, StoreError, refresh};

/// Where a branch became partial, and the version of the value that made it so.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Mark {
    pub(crate) since_seq: u64,
    pub(crate) schema_version: u32,
}

impl From<Partial> for Mark {
    fn from(p: Partial) -> Mark {
        Mark {
            since_seq: p.seq,
            schema_version: p.schema_version,
        }
    }
}

impl Mark {
    /// Whether the state after `seq` is partial.
    pub(crate) fn covers(&self, seq: u64) -> bool {
        seq >= self.since_seq
    }

    /// `NEWER_FORMAT` for a write to `branch`, which is partial from here.
    pub(crate) fn refusal(&self, branch: &str) -> StoreError {
        CoreError::new(
            "NEWER_FORMAT",
            format!(
                "branch {branch:?} holds changes from Finisher model {} this Finisher (model \
                 {SCHEMA_VERSION}) reads only in part, from seq {}: it is read-only here",
                self.schema_version, self.since_seq
            ),
        )
        .with_details(json!({
            "kind": "branch", "branch": branch, "class": "additive",
            "sinceSeq": self.since_seq, "schemaVersion": self.schema_version,
            "supported": SCHEMA_VERSION,
        }))
        .with_fix("update Finisher to edit this branch")
        .into()
    }
}

/// The earlier of two marks.
fn earliest(a: Option<Mark>, b: Option<Mark>) -> Option<Mark> {
    match (a, b) {
        (Some(a), Some(b)) => Some(if b.since_seq < a.since_seq { b } else { a }),
        (a, b) => a.or(b),
    }
}

/// The key of a fork snapshot row taken from a partial parent: `{seq, schemaVersion}` of the
/// parent's [`Mark`]. The state in it is what the writer could build; a reader that still
/// reads `schemaVersion` only in part marks the branch partial from there ([`marked`]). One
/// that supports it builds more than the row holds, so it does not use the row
/// ([`superseded`]): the fork state comes from the parent's records again.
pub(crate) const PARTIAL_KEY: &str = "partialSince";

/// The mark a snapshot row's [`PARTIAL_KEY`] gives this Finisher: the one it names while its
/// version is above this one, else none (`seq`: the row's, when the key names none).
pub(crate) fn marked(row: &serde_json::Value, seq: u64) -> Option<Mark> {
    let since = row.get(PARTIAL_KEY)?;
    let schema_version = since["schemaVersion"]
        .as_u64()
        .and_then(|v| u32::try_from(v).ok())
        .filter(|v| *v > SCHEMA_VERSION)?;
    Some(Mark {
        since_seq: since["seq"].as_u64().unwrap_or(seq),
        schema_version,
    })
}

/// Whether a snapshot row is marked [`PARTIAL_KEY`] at a version this Finisher supports (or
/// at none): older code built it in part from records this code reads in full, so it is
/// passed over like a missing row (`crate::db::decode_snapshot`).
pub(crate) fn superseded(row: &serde_json::Value) -> bool {
    row.get(PARTIAL_KEY).is_some() && marked(row, 0).is_none()
}

/// The partial mark of `branch` (module docs): the earliest seq of its lineage where a newer
/// record's tolerant read or replay left something out, a newer snapshot row dropped
/// something, or a fork snapshot says its parent was partial.
pub(crate) fn mark(conn: &Connection, branch: &str) -> Result<Option<Mark>, StoreError> {
    #[cfg(test)]
    SCANS.with(|c| c.set(c.get() + 1));
    let mut found = None;
    let version = i64::from(SCHEMA_VERSION);
    for seg in lineage(conn, branch)? {
        let through = seg.through.map_or(Ok(i64::MAX), to_i64)?;
        let after = to_i64(seg.after)?;
        let (first, last): (Option<i64>, Option<i64>) = conn
            .prepare_cached(
                "SELECT MIN(seq), MAX(seq) FROM txs WHERE branch = ?1 AND seq > ?2
                 AND seq <= ?3 AND schema_version > ?4",
            )?
            .query_row(params![seg.branch, after, through, version], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        if let (Some(first), Some(last)) = (first, last) {
            // The state before the first newer row, then each row up to the last newer one.
            let from = to_u64(first)? - 1;
            let mut project = lineage::state_at(conn, &seg.branch, from)?;
            for row in db::record_rows_in(conn, &seg.branch, from, Some(to_u64(last)?))? {
                let (applied, _, left) = db::replay_row_partial(&project, &seg.branch, &row)?;
                if let Some(p) = left {
                    found = earliest(found, Some(p.into()));
                    break;
                }
                project = applied.project;
            }
        }
        let mut snaps = conn.prepare_cached(
            "SELECT seq, json FROM snapshots WHERE branch = ?1 AND seq >= ?2 AND seq <= ?3
             AND (json_extract(json, '$.schemaVersion') > ?4
                  OR json_extract(json, '$.partialSince.schemaVersion') > ?4) ORDER BY seq",
        )?;
        let snaps: Vec<(i64, String)> = snaps
            .query_map(params![seg.branch, after, through, version], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?
            .collect::<Result<_, _>>()?;
        for (seq, json) in snaps {
            let value: serde_json::Value = serde_json::from_str(&json)?;
            if let Some(at) = marked(&value, to_u64(seq)?) {
                found = earliest(found, Some(at));
                break;
            }
            if superseded(&value) {
                continue;
            }
            let schema_version = value["schemaVersion"]
                .as_u64()
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or(SCHEMA_VERSION);
            // One that does not decode is passed over (`db::decode_snapshot`).
            if let Ok((_, true)) = read_snapshot(value) {
                let at = Mark {
                    since_seq: to_u64(seq)?,
                    schema_version,
                };
                found = earliest(found, Some(at));
                break;
            }
        }
    }
    Ok(found)
}

#[cfg(test)]
thread_local! {
    static SCANS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// How many times [`mark`] ran on this thread (tests: an own append runs none).
#[cfg(test)]
pub(crate) fn scans() -> u64 {
    SCANS.with(std::cell::Cell::get)
}

impl Store {
    /// The partial mark of branch `id`'s head, if it has one (a branch that cannot be read
    /// has none here: its read reports why).
    pub(crate) fn partial_of(&self, id: &str) -> Option<Mark> {
        let mut heads = self.heads.borrow_mut();
        refresh(&self.conn, &mut heads, id).ok()?;
        heads.get(id).and_then(|h| h.partial)
    }
}

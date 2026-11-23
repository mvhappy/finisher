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
//! The mark is derived, never stored: from the lineage's rows above this model version and its
//! snapshot rows at a newer version ([`mark`]), and from each row a cached head replays
//! (`crate::heads::refresh`). An import stores a newer record whose known ops do not all apply
//! only on a lineage already partial (`crate::import`), so both ways agree.

use fin_core::upgrade::{Partial, read_snapshot};
use fin_core::{CoreError, SCHEMA_VERSION};
use rusqlite::{Connection, params};
use serde_json::json;

use crate::branch::lineage::lineage;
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

/// The partial mark of `branch` (module docs): the earliest seq of its lineage where a newer
/// record's tolerant read left something out, or a newer snapshot row dropped something.
pub(crate) fn mark(conn: &Connection, branch: &str) -> Result<Option<Mark>, StoreError> {
    let mut found = None;
    let version = i64::from(SCHEMA_VERSION);
    for seg in lineage(conn, branch)? {
        let through = seg.through.map_or(Ok(i64::MAX), to_i64)?;
        let after = to_i64(seg.after)?;
        let mut rows = conn.prepare_cached(
            "SELECT seq, record_bytes FROM txs WHERE branch = ?1 AND seq > ?2 AND seq <= ?3
             AND schema_version > ?4 ORDER BY seq",
        )?;
        let rows: Vec<(i64, Vec<u8>)> = rows
            .query_map(params![seg.branch, after, through, version], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?
            .collect::<Result<_, _>>()?;
        for (seq, bytes) in rows {
            let seq = to_u64(seq)?;
            if let Some(p) = db::parse_record_partial(Some(seq), &bytes)?.1 {
                found = earliest(found, Some(p.into()));
                break;
            }
        }
        let mut snaps = conn.prepare_cached(
            "SELECT seq, json FROM snapshots WHERE branch = ?1 AND seq >= ?2 AND seq <= ?3
             AND json_extract(json, '$.schemaVersion') > ?4 ORDER BY seq",
        )?;
        let snaps: Vec<(i64, String)> = snaps
            .query_map(params![seg.branch, after, through, version], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?
            .collect::<Result<_, _>>()?;
        for (seq, json) in snaps {
            let value: serde_json::Value = serde_json::from_str(&json)?;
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

impl Store {
    /// The partial mark of branch `id`'s head, if it has one (a branch that cannot be read
    /// has none here: its read reports why).
    pub(crate) fn partial_of(&self, id: &str) -> Option<Mark> {
        let mut heads = self.heads.borrow_mut();
        refresh(&self.conn, &mut heads, id).ok()?;
        heads.get(id).and_then(|h| h.partial)
    }
}

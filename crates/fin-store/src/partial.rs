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
//! The mark is derived, never stored, with the head it belongs to (`crate::heads::build`):
//! from the snapshot the head's state starts from (one that dropped something, or a fork
//! snapshot taken from a partial parent, [`PARTIAL_KEY`]: a branch needs a snapshot at its
//! fork, so that one is written, and says so; a reader that supports the version it names
//! rebuilds the fork state from the parent instead), from each row replayed on it whose read
//! or replay left anything out (an op that did not decode, a key nobody read, an op that did
//! not apply), and from any newer record of the lineage whose read left something out. So a
//! head and its mark always come from the same snapshot basis (`crate::basis`); a cached head
//! keeps both while that basis holds.
//!
//! A state below the head has a mark of its own ([`mark_at`]), from the basis of that seq: the
//! head may rest on a newer snapshot read in full while a lower seq rests on an older one read
//! in part. So output derived from the state at a seq (a fork snapshot, a `.fsnap`) asks the
//! mark of that seq, never the head's.

use fin_core::upgrade::Partial;
use fin_core::{CoreError, SCHEMA_VERSION};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::json;

use crate::branch::lineage::LineageSeg;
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
pub(crate) fn earliest(a: Option<Mark>, b: Option<Mark>) -> Option<Mark> {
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

/// The partial mark of `branch`'s state after `seq`, as a cold read of that seq builds it
/// (`crate::branch::lineage::build`, with the newer records through `seq` whose read left
/// something out). Not the head's mark (`crate::heads::Head::partial`): the head may rest on a newer snapshot read in
/// full while the state at a lower seq is built from an older basis read in part (a fork
/// snapshot marked [`PARTIAL_KEY`], a newer snapshot that dropped something, a skipped op),
/// so a fork, a `.fsnap` or any other state-derived output at `seq` asks this. A branch with
/// nothing newer to read through `seq` has none, and builds nothing.
pub(crate) fn mark_at(
    conn: &Connection,
    branch: &str,
    seq: u64,
) -> Result<Option<Mark>, StoreError> {
    let segs = crate::branch::lineage::lineage(conn, branch)?;
    if plain(conn, &segs, seq)? {
        return Ok(None);
    }
    let built = crate::branch::lineage::build(conn, &segs, seq, false)?;
    let read = crate::branch::lineage::read_mark(conn, &segs, 0, seq)?;
    Ok(earliest(read, built.mark))
}

/// Whether a cold read of the lineage `segs` at `upto` reads nothing above this model
/// version, so it cannot be partial: no record of its lineage at or below `upto` is newer (a
/// probe of `txs_newer` per lineage branch, no row read when there is none), and the snapshot
/// its state starts from (the newest row at or below `upto` of the first lineage branch that
/// has one) is at or below this version and not marked [`PARTIAL_KEY`]. `false` says only
/// that the state has to be built to know.
fn plain(conn: &Connection, segs: &[LineageSeg], upto: u64) -> Result<bool, StoreError> {
    let version = i64::from(SCHEMA_VERSION);
    let range = |seg: &LineageSeg| -> Option<(i64, i64)> {
        let hi = seg.through.map_or(upto, |t| t.min(upto));
        let to = |v: u64| i64::try_from(v).unwrap_or(i64::MAX);
        (hi >= seg.after).then(|| (to(seg.after), to(hi)))
    };
    for (after, hi, seg) in segs.iter().filter_map(|s| range(s).map(|(a, h)| (a, h, s))) {
        let newer: bool = conn
            .prepare_cached(NEWER_PROBE)?
            .query_row(params![seg.branch, after, hi, version], |r| r.get(0))?;
        if newer {
            return Ok(false);
        }
    }
    for (after, hi, seg) in segs.iter().filter_map(|s| range(s).map(|(a, h)| (a, h, s))) {
        let start: Option<bool> = conn
            .prepare_cached(START_PROBE)?
            .query_row(params![seg.branch, after, hi, version], |r| r.get(0))
            .optional()?;
        if let Some(plain) = start {
            return Ok(plain);
        }
    }
    Ok(false)
}

/// Whether a branch holds a record above a model version (`?4`) with `?2 < seq <= ?3`: through
/// the index `txs_newer` (migration 0012).
pub(crate) const NEWER_PROBE: &str = "SELECT EXISTS (SELECT 1 FROM txs WHERE branch = ?1
     AND schema_version > ?4 AND seq > ?2 AND seq <= ?3)";

/// Whether a branch's newest snapshot with `?2 <= seq <= ?3` is plain: at or below a model
/// version (`?4`), not marked [`PARTIAL_KEY`]. No row when it has none there.
const START_PROBE: &str = "SELECT COALESCE(json_extract(json, '$.schemaVersion'), 0) <= ?4
     AND json_extract(json, '$.partialSince') IS NULL
     FROM snapshots WHERE branch = ?1 AND seq >= ?2 AND seq <= ?3 ORDER BY seq DESC LIMIT 1";

/// How many heads this thread built cold (`crate::heads::build`; tests: an own append builds
/// none).
#[cfg(test)]
pub(crate) fn scans() -> u64 {
    crate::heads::cold_heads_for_test()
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

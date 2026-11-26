//! Row access for `txs`: building, inserting, reading and replaying commit records.

use std::collections::BTreeMap;

use fin_core::upgrade::{Partial, read_record};
use fin_core::{
    Applied, CoreError, Diff, Link, Op, Project, Record, RecordKind, SCHEMA_VERSION, Tx,
    apply_committed, apply_committed_tolerant, encode_record, resolve_ops, upcast_diff,
};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;

use super::{hash_bytes, to_i64, to_u64};
use crate::StoreError;

/// The record a commit of `intent` at `seq` stores (spec §3.3), of kind `link`. For an edit
/// these are the bytes migration 0001 wrote for sub-project 2 history
/// (`migration_0001_matches_encode_record`).
pub(crate) fn new_record(
    seq: u64,
    link: Link,
    intent: Tx,
    inverse: Vec<Op>,
    bindings: BTreeMap<String, String>,
    parent_hash: Option<String>,
    committed_at: i64,
) -> Result<Record, StoreError> {
    let resolved = resolve_ops(&intent.ops, &bindings)?;
    let mut record = Record::new_edit(
        intent.tx_id.clone(),
        seq,
        intent.schema_version,
        parent_hash,
        intent.author.clone(),
        committed_at,
        intent,
        resolved,
        inverse,
        bindings,
    );
    record.set_link(link);
    Ok(record)
}

/// `record`'s link for its [`CommittedTx`]: `None` for an edit.
pub(crate) fn committed_link(record: &Record) -> Result<Option<Box<Link>>, CoreError> {
    if record.kind == RecordKind::Edit {
        return Ok(None);
    }
    record.link().map(|l| Some(Box::new(l)))
}

/// The `record_links` row of a non-`edit` record (none for an edit).
///
/// - `origin`, `origin_hash`, `from_branch`, `merge_id`: as in the record (`merge`,
///   `cherryPick`);
/// - `targets`: a JSON array of what the record acts on: the units of an `undo`, the `undo` of a
///   `redo`, the merge group of a `revert`, the branch of a `branch` or `branchSet`;
/// - `name`: of a `checkpoint`, `branch` or `branchSet`;
/// - `recovers`: the quarantined record a recovery's record stands for (plan 4B Decision 27).
fn insert_link(conn: &Connection, branch: &str, record: &Record) -> Result<(), StoreError> {
    let Some(l) = link_row(branch, record)? else {
        return Ok(());
    };
    conn.execute(
        "INSERT INTO record_links (tx_id, branch, seq, kind, author, origin, origin_hash,
                                   from_branch, merge_id, targets, name, recovers)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            l.tx_id,
            l.branch,
            l.seq,
            l.kind,
            l.author,
            l.origin,
            l.origin_hash,
            l.from_branch,
            l.merge_id,
            l.targets,
            l.name,
            l.recovers,
        ],
    )?;
    Ok(())
}

/// A `record_links` row, without its `ignored` mark ([`insert_link`] has the columns).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LinkRow {
    pub(crate) tx_id: String,
    pub(crate) branch: String,
    pub(crate) seq: i64,
    pub(crate) kind: String,
    pub(crate) author: String,
    pub(crate) origin: Option<String>,
    pub(crate) origin_hash: Option<String>,
    pub(crate) from_branch: Option<String>,
    pub(crate) merge_id: Option<String>,
    pub(crate) targets: Option<String>,
    pub(crate) name: Option<String>,
    pub(crate) recovers: Option<String>,
}

/// The `record_links` row `record` on `branch` gets (none for an edit), as [`insert_link`]
/// writes it.
pub(crate) fn link_row(branch: &str, record: &Record) -> Result<Option<LinkRow>, StoreError> {
    let Some(link) = committed_link(record)? else {
        return Ok(None);
    };
    let link = *link;
    let (mut origin, mut origin_hash, mut from, mut merge_id, mut name) =
        (None, None, None, None, None);
    let targets: Option<Vec<String>> = match link {
        Link::Edit => None,
        Link::Undo { undoes } => Some(undoes),
        Link::Redo { redoes } => Some(vec![redoes]),
        Link::Merge {
            merge_id: m,
            from: f,
            origin: o,
            ..
        } => {
            (merge_id, from, origin) = (Some(m), Some(f), Some(o));
            None
        }
        Link::CherryPick {
            origin: o,
            from: f,
            origin_hash: h,
            ..
        } => {
            (origin, from, origin_hash) = (Some(o), Some(f), h);
            None
        }
        Link::Revert { reverts } => Some(vec![reverts]),
        Link::Checkpoint { name: n, .. } => {
            name = Some(n);
            None
        }
        Link::Branch {
            branch_id, name: n, ..
        } => {
            name = Some(n);
            Some(vec![branch_id])
        }
        Link::BranchSet {
            branch_id, name: n, ..
        } => {
            name = n;
            Some(vec![branch_id])
        }
        // The origins it names go into the `drops` index (`crate::drops_index`), not here.
        Link::Drop { from: f, .. } => {
            from = Some(f);
            None
        }
        // The txIds it marks present are its targets (#639).
        Link::Present {
            merge_id: m,
            from: f,
            present,
            ..
        } => {
            (merge_id, from) = (Some(m), Some(f));
            Some(present)
        }
    };
    Ok(Some(LinkRow {
        tx_id: record.tx_id.clone(),
        branch: branch.to_string(),
        seq: to_i64(record.seq)?,
        kind: kind_text(record.kind)?,
        author: record.author.clone(),
        origin,
        origin_hash,
        from_branch: from,
        merge_id,
        targets: targets.map(|t| serde_json::to_string(&t)).transpose()?,
        name,
        recovers: record.recovers.clone(),
    }))
}

/// Appends `record` (committed at `epoch`, not exported) on `branch`. The stored bytes are the record's
/// encoding and `tx_hash` is their hash, so what is hashed is exactly what is stored. Returns
/// that hash.
pub(crate) fn insert_tx(
    conn: &Connection,
    branch: &str,
    record: &Record,
    diff: &Diff,
    epoch: u64,
) -> Result<String, StoreError> {
    let bytes = encode_record(record);
    if bytes.len() > crate::segment::MAX_RECORD_BYTES {
        // Exported, it could not fit a segment that every reader accepts.
        return Err(CoreError::new(
            "TX_TOO_LARGE",
            format!(
                "transaction {} is {} bytes as a record; the limit is {}",
                record.tx_id,
                bytes.len(),
                crate::segment::MAX_RECORD_BYTES
            ),
        )
        .with_details(serde_json::json!({
            "txId": record.tx_id,
            "bytes": bytes.len(),
            "limit": crate::segment::MAX_RECORD_BYTES,
        }))
        .with_fix("split the edit into several smaller transactions")
        .into());
    }
    let tx_hash = hash_bytes(&bytes);
    conn.execute(
        "INSERT INTO txs (seq, branch, tx_id, kind, record_bytes, tx_hash, parent_hash, epoch,
                          exported, diff, schema_version, author, committed_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?12, 0, ?8, ?9, ?10, ?11)",
        params![
            to_i64(record.seq)?,
            branch,
            record.tx_id,
            kind_text(record.kind)?,
            bytes,
            tx_hash,
            record.parent_hash,
            serde_json::to_string(diff)?,
            record.schema_version,
            record.author,
            record.committed_at,
            to_i64(epoch)?,
        ],
    )?;
    insert_link(conn, branch, record)?;
    crate::drops_index::insert(conn, branch, record)?;
    Ok(tx_hash)
}

/// Appends a record taken from the project folder: its exact `bytes` (whose hash is
/// `tx_hash`), already exported, at `epoch`. `schema_version` is the version the bytes were
/// written with (`record` is upcast). `diff` `None`: not computed yet (a rebuild seeded from a
/// snapshot, [`crate::diffs`]).
#[allow(clippy::too_many_arguments)]
pub(crate) fn insert_imported(
    conn: &Connection,
    branch: &str,
    record: &Record,
    bytes: &[u8],
    tx_hash: &str,
    schema_version: u32,
    diff: Option<&Diff>,
    epoch: u64,
) -> Result<(), StoreError> {
    let diff = match diff {
        Some(d) => serde_json::to_string(d)?,
        None => crate::diffs::NOT_STORED.to_string(),
    };
    conn.execute(
        "INSERT INTO txs (seq, branch, tx_id, kind, record_bytes, tx_hash, parent_hash, epoch,
                          exported, diff, schema_version, author, committed_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1, ?9, ?10, ?11, ?12)",
        params![
            to_i64(record.seq)?,
            branch,
            record.tx_id,
            kind_text(record.kind)?,
            bytes,
            tx_hash,
            record.parent_hash,
            to_i64(epoch)?,
            diff,
            schema_version,
            record.author,
            record.committed_at,
        ],
    )?;
    insert_link(conn, branch, record)?;
    crate::drops_index::insert(conn, branch, record)?;
    Ok(())
}

/// A `txs` row as stored: `(seq, tx_id, record_bytes)`.
pub(crate) type RecordRow = (u64, String, Vec<u8>);

/// The raw rows of `branch` with `seq > after`, in order.
pub(crate) fn record_rows(
    conn: &Connection,
    branch: &str,
    after: u64,
) -> Result<Vec<RecordRow>, StoreError> {
    record_rows_in(conn, branch, after, None)
}

/// The raw rows of `branch` with `after < seq <= through` (`None`: no upper bound), in order.
pub(crate) fn record_rows_in(
    conn: &Connection,
    branch: &str,
    after: u64,
    through: Option<u64>,
) -> Result<Vec<RecordRow>, StoreError> {
    let mut stmt = conn.prepare_cached(
        "SELECT seq, tx_id, record_bytes FROM txs WHERE branch = ?1 AND seq > ?2 AND seq <= ?3
         ORDER BY seq",
    )?;
    let through = through.map_or(Ok(i64::MAX), to_i64)?;
    let rows = stmt.query_map(params![branch, to_i64(after)?, through], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Vec<u8>>(2)?,
        ))
    })?;
    rows.map(|r| {
        let (seq, tx_id, bytes) = r?;
        Ok((to_u64(seq)?, tx_id, bytes))
    })
    .collect()
}

/// The `kind` column: the record's serialised, camelCase kind (`edit`, `cherryPick`).
pub(crate) fn kind_text(kind: RecordKind) -> Result<String, StoreError> {
    Ok(fin_core::kind_name(kind))
}

/// Bytes to a [`Record`]: not JSON, or not a record, is `INVALID_FORMAT` with
/// `details {kind: "record", reason}`, plus `seq` when the row is known. A record one model
/// version up whose floor this code meets is read tolerantly ([`parse_record_partial`]).
pub(crate) fn parse_record(seq: Option<u64>, bytes: &[u8]) -> Result<Record, CoreError> {
    parse_record_partial(seq, bytes).map(|(r, _)| r)
}

/// [`parse_record`], and what its tolerant read left out (arch D39, `crate::partial`).
pub(crate) fn parse_record_partial(
    seq: Option<u64>,
    bytes: &[u8],
) -> Result<(Record, Option<Partial>), CoreError> {
    parse_record_full(seq, bytes, None)
        .map(|(r, p, _)| (r, p))
        .map_err(CoreError::from)
}

/// [`parse_record`], and the row's stored diff through [`stored_diff`] when `diff` is given:
/// the record's bytes are parsed once for both.
pub(crate) fn parse_record_with_diff(
    seq: Option<u64>,
    bytes: &[u8],
    diff: Option<&str>,
) -> Result<(Record, Option<Diff>), StoreError> {
    parse_record_full(seq, bytes, diff).map(|(r, _, d)| (r, d))
}

/// [`parse_record_with_diff`], and what the record's tolerant read left out.
pub(crate) fn parse_record_full(
    seq: Option<u64>,
    bytes: &[u8],
    diff: Option<&str>,
) -> Result<(Record, Option<Partial>, Option<Diff>), StoreError> {
    let with_seq = |mut e: CoreError| {
        if let (Some(seq), Value::Object(map)) = (seq, &mut e.details) {
            map.insert("seq".into(), serde_json::json!(seq));
        }
        e
    };
    let value: Value = serde_json::from_slice(bytes).map_err(|e| {
        with_seq(
            CoreError::new(
                "INVALID_FORMAT",
                format!("a stored record is not JSON: {e}"),
            )
            .with_details(serde_json::json!({ "kind": "record", "reason": e.to_string() })),
        )
    })?;
    // The record first: a newer one is refused (or read tolerantly) before its diff is read.
    // Its raw JSON is kept only where the diff's reading needs it (a v1 record's ops, a newer
    // record's version); any other reads as `Null` there.
    let version = value["schemaVersion"].as_u64();
    let raw = diff
        .filter(|_| version.is_some_and(|v| v == 1 || v > u64::from(SCHEMA_VERSION)))
        .map(|_| value.clone());
    let (record, partial) = read_record(value).map_err(with_seq)?;
    let diff = diff
        .map(|d| {
            let dropped = partial.as_ref().map_or(&[][..], |p| &p.dropped);
            stored_diff(raw.as_ref().unwrap_or(&Value::Null), d, dropped).map_err(|e| match e {
                StoreError::Core(e) => with_seq(e).into(),
                e => e,
            })
        })
        .transpose()?;
    Ok((record, partial, diff))
}

/// A row's `txs.diff` in the current shape, for its record's raw JSON `record` (plan 4C
/// Decision 5). Every reader of `txs.diff` goes through here: a diff stored by 4B or earlier
/// (v1-shaped, never rewritten) is upcast against the record's raw v1 `intent.ops`.
///
/// The diff of a record one model version up is read tolerantly
/// (`fin_core::upgrade::read_diff`, arch D39). It is stored in the record's op indices; read,
/// it is renumbered as the decoded intent indexes its ops (`dropped`: the stored indices of
/// the ops the record's read left out, `fin_core::upgrade::decoded_diff`).
pub(crate) fn stored_diff(
    record: &Value,
    diff: &str,
    dropped: &[usize],
) -> Result<Diff, StoreError> {
    let diff: Value = serde_json::from_str(diff)?;
    if record["schemaVersion"]
        .as_u64()
        .is_some_and(|v| v > u64::from(SCHEMA_VERSION))
    {
        let read = fin_core::upgrade::read_diff(diff);
        return Ok(fin_core::upgrade::decoded_diff(read, dropped));
    }
    let v1_ops: &[Value] = if record["schemaVersion"] == 1 {
        record["intent"]["ops"]
            .as_array()
            .map_or(&[], Vec::as_slice)
    } else {
        &[]
    };
    Ok(upcast_diff(diff, v1_ops)?)
}

/// The placements record `tx_id` stored (`Record::placements`; empty for a record that has
/// none, or none stored).
pub(crate) fn placements_of(
    conn: &Connection,
    tx_id: &str,
) -> Result<Vec<fin_core::rebase::placement::Placement>, StoreError> {
    let bytes: Option<Vec<u8>> = conn
        .query_row(
            "SELECT record_bytes FROM txs WHERE tx_id = ?1",
            params![tx_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(match bytes {
        Some(b) => parse_record(None, &b)?.placements,
        None => Vec::new(),
    })
}

/// Applies the stored record `bytes` to `project`: upcasts it and re-applies its intent with the
/// recorded bindings fixing every id ([`apply_committed`]: structural checks only, no policy and
/// no comparison with the stored diff), so history is never re-judged.
///
/// Structural damage is `REPLAY_FAILED` with `details {txId, cause}`. Bytes that are not JSON, or
/// not a record (or newer than this Finisher), are the error of [`parse_record`].
pub fn replay_record(project: &Project, bytes: &[u8]) -> Result<Applied, StoreError> {
    let (record, partial) = parse_record_partial(None, bytes)?;
    Ok(apply_record(project, &record, partial.as_ref())?.0)
}

/// `record` replayed on `project`: [`apply_committed`] at or below this model version; above
/// it (a record [`read_record`] read tolerantly, `read` what that read left out),
/// [`apply_committed_tolerant`], whose diff names each op by its index in the stored record.
/// Also the stored indices of the ops that did not apply (none at or below this version).
pub(crate) fn apply_record(
    project: &Project,
    record: &Record,
    read: Option<&Partial>,
) -> Result<(Applied, Vec<usize>), CoreError> {
    if record.schema_version > SCHEMA_VERSION {
        let dropped = read.map_or(&[][..], |p| &p.dropped);
        apply_committed_tolerant(project, &record.intent, &record.bindings, dropped)
    } else {
        apply_committed(project, &record.intent, &record.bindings).map(|a| (a, Vec::new()))
    }
}

/// What a record's tolerant read and replay left out together: `partial` (its read), plus the
/// `skipped` ops that did not apply.
pub(crate) fn left_out(
    partial: Option<Partial>,
    record: &Record,
    skipped: &[usize],
) -> Option<Partial> {
    if skipped.is_empty() {
        return partial;
    }
    let mut p = partial.unwrap_or(Partial {
        seq: record.seq,
        schema_version: record.schema_version,
        skipped_ops: 0,
        ignored_keys: 0,
        dropped: Vec::new(),
    });
    p.skipped_ops += skipped.len();
    Some(p)
}

/// One stored row replayed ([`replay_row_parts`]): the result, the record, what its tolerant
/// read left out (`read`: an op that did not decode, a key nobody read) and the stored
/// indices of the ops that decoded but did not apply (`skipped`).
pub(crate) struct Replayed {
    pub(crate) applied: Applied,
    pub(crate) record: Record,
    pub(crate) read: Option<Partial>,
    pub(crate) skipped: Vec<usize>,
}

impl Replayed {
    /// Both together ([`left_out`]).
    pub(crate) fn left(&self) -> Option<Partial> {
        left_out(self.read.clone(), &self.record, &self.skipped)
    }

    /// The stored indices of every op the replay left out (dropped at the read or skipped at
    /// apply), ascending: verify leaves their entries out of a stored diff.
    pub(crate) fn left_ops(&self) -> Vec<usize> {
        let mut all: Vec<usize> = self
            .read
            .as_ref()
            .map(|p| p.dropped.clone())
            .unwrap_or_default();
        all.extend(&self.skipped);
        all.sort_unstable();
        all.dedup();
        all
    }
}

/// [`replay_record`] for the row `(seq, tx_id)` of `branch`. The record must be the row's own:
/// a different `seq`, `txId` or branch is `REPLAY_FAILED` with `details {seq, txId, recordSeq,
/// recordTxId, branch}` (damage, like any record that does not belong in the history). Failures
/// carry `details.seq`.
pub(crate) fn replay_row(
    project: &Project,
    branch: &str,
    row: &RecordRow,
) -> Result<Applied, StoreError> {
    replay_row_record(project, branch, row).map(|(applied, _)| applied)
}

/// [`replay_row`], and the record it parsed (once) from the row.
pub(crate) fn replay_row_record(
    project: &Project,
    branch: &str,
    row: &RecordRow,
) -> Result<(Applied, Record), StoreError> {
    replay_row_partial(project, branch, row).map(|(a, r, _)| (a, r))
}

/// [`replay_row_record`], and what the record's tolerant read and replay left out
/// ([`left_out`]).
pub(crate) fn replay_row_partial(
    project: &Project,
    branch: &str,
    row: &RecordRow,
) -> Result<(Applied, Record, Option<Partial>), StoreError> {
    let r = replay_row_parts(project, branch, row)?;
    let left = r.left();
    Ok((r.applied, r.record, left))
}

/// [`replay_row_partial`], with what was left out kept apart ([`Replayed`]).
pub(crate) fn replay_row_parts(
    project: &Project,
    branch: &str,
    (seq, tx_id, bytes): &RecordRow,
) -> Result<Replayed, StoreError> {
    #[cfg(any(test, feature = "test-hooks"))]
    super::REPLAYS.with(|c| c.set(c.get() + 1));
    let (record, partial) = parse_record_partial(Some(*seq), bytes)?;
    if record.seq != *seq || record.tx_id != *tx_id || record.intent.branch != branch {
        return Err(CoreError::new(
            "REPLAY_FAILED",
            format!("the record stored at seq {seq} (tx {tx_id}) is another record"),
        )
        .with_details(serde_json::json!({
            "seq": seq, "txId": tx_id, "branch": branch,
            "recordSeq": record.seq, "recordTxId": record.tx_id,
            "recordBranch": record.intent.branch,
        }))
        .with_fix("the stored history is damaged; restore the project from a backup")
        .into());
    }
    let (applied, skipped) =
        apply_record(project, &record, partial.as_ref()).map_err(|mut e| {
            if let serde_json::Value::Object(map) = &mut e.details {
                map.insert("seq".into(), serde_json::json!(seq));
            }
            StoreError::from(e)
        })?;
    Ok(Replayed {
        applied,
        record,
        read: partial,
        skipped,
    })
}

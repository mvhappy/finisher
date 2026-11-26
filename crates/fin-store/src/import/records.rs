//! Reading and storing single records for [`super::apply`]: the stop reasons, seed lookup and
//! the per-record steps.

use std::collections::HashMap;

use fin_core::upgrade::Partial;
use fin_core::{CommittedTx, CoreError, SCHEMA_VERSION};
use rusqlite::params;
use serde::Deserialize;
use serde_json::json;

use super::ctx::Ctx;
use super::known::broken;

use crate::chain::{Resolution, SegRef};
use crate::db::{self, SNAPSHOT_EVERY, hash_bytes, to_i64};

use crate::names::{SegmentName, hash12};
use crate::partial::{Mark, earliest};
use crate::{Head, ServedTx, StoreError};

pub(super) enum Stop {
    /// A record that needs a newer Finisher: the `NEWER_FORMAT` refusal, with its versions,
    /// floor, class, seq and segment.
    Newer(CoreError),
    Failed(CoreError),
    Db(StoreError),
}

impl From<StoreError> for Stop {
    fn from(e: StoreError) -> Self {
        Stop::Db(e)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Version {
    pub(super) schema_version: u32,
}

/// The highest seed of `branch` that this resolution reaches from the branch's start (seq
/// `start + 1`: 1 on `main`, its fork seq + 1 on a branch) and whose records up to it all
/// read as this branch's, below the first `branch` or `branchSet` record (those are folded
/// into the index and a `branch` record's fork state is replayed, so they are never stored
/// unreplayed; replay goes on from the seed) (module docs, step 3). A seq whose snapshots
/// disagree is passed over.
pub(super) fn seed_for<'s>(
    ctx: &Ctx<'s>,
    branch: &str,
    start: u64,
    res: &Resolution,
) -> Option<&'s super::Seed> {
    let mut on_chain = HashMap::new();
    for slice in &res.apply {
        for (bytes, meta) in slice.records().zip(slice.txs()) {
            on_chain.insert(meta.seq, (meta.tx_hash.as_str(), bytes, meta, slice));
        }
    }
    // Seeds stop below the first branch-index record on the chain.
    let mut below = u64::MAX;
    let mut seqs: Vec<&u64> = on_chain.keys().collect();
    seqs.sort();
    for seq in seqs {
        let (_, bytes, meta, slice) = &on_chain[seq];
        if read(branch, slice, bytes, meta).is_ok_and(|r| {
            matches!(
                r.kind,
                fin_core::RecordKind::Branch | fin_core::RecordKind::BranchSet
            )
        }) {
            below = *seq;
            break;
        }
    }
    let readable = |through: u64| {
        (start + 1..=through).all(|seq| {
            on_chain
                .get(&seq)
                .is_some_and(|(_, bytes, meta, slice)| read(branch, slice, bytes, meta).is_ok())
        })
    };
    let mut found: Vec<&'s super::Seed> = ctx
        .seeds
        .iter()
        .filter(|s| s.branch == branch && s.seq > start && s.seq < below)
        .filter(|s| on_chain.get(&s.seq).is_some_and(|(h, ..)| *h == s.tx_hash))
        .collect();
    found.sort_by_key(|s| std::cmp::Reverse(s.seq));
    // The highest seq at which every snapshot holds the same (upcast) state: one at which
    // two disagree seeds nothing, and the next lower is tried (#577, spec §3.8).
    found
        .chunk_by(|a, b| a.seq == b.seq)
        .find(|at| at.iter().all(|s| s.project == at[0].project))
        .map(|at| at[0])
        .filter(|s| readable(s.seq))
}

/// Stores one record of a seeded range: read, not replayed (no diff yet).
pub(super) fn unreplayed(
    ctx: &mut Ctx,
    branch: &str,
    slice: &SegRef,
    bytes: &[u8],
    meta: &crate::chain::RecMeta,
) -> Result<(), StoreError> {
    let record = match read(branch, slice, bytes, meta) {
        Ok(r) => r,
        Err(Stop::Db(e)) => return Err(e),
        Err(_) => {
            return Err(broken(
                branch,
                format!("seeded record {} does not read", meta.tx_id),
            ));
        }
    };
    let version = serde_json::from_slice::<Version>(bytes)
        .map(|v| v.schema_version)
        .unwrap_or(record.schema_version);
    db::insert_imported(
        ctx.txn,
        branch,
        &record,
        bytes,
        &meta.tx_hash,
        version,
        None,
        slice.header().epoch,
    )?;
    ctx.added(&meta.tx_id, &meta.tx_hash);
    Ok(())
}

/// Upcasts one record and checks it is the one the chain says, on `branch`.
pub(super) fn read(
    branch: &str,
    slice: &SegRef,
    bytes: &[u8],
    meta: &crate::chain::RecMeta,
) -> Result<fin_core::Record, Stop> {
    read_partial(branch, slice, bytes, meta).map(|(r, _)| r)
}

/// [`read`], and what the record's tolerant read left out (arch D39, `crate::partial`).
fn read_partial(
    branch: &str,
    slice: &SegRef,
    bytes: &[u8],
    meta: &crate::chain::RecMeta,
) -> Result<(fin_core::Record, Option<Partial>), Stop> {
    let with = |mut e: CoreError| {
        if let serde_json::Value::Object(map) = &mut e.details {
            map.insert("seq".into(), json!(meta.seq));
            map.insert("segment".into(), json!(slice.hash()));
        }
        e
    };
    let (record, partial) = match db::parse_record_partial(Some(meta.seq), bytes) {
        Ok(r) => r,
        Err(e) if e.code == "NEWER_FORMAT" => return Err(Stop::Newer(with(e))),
        Err(e) => return Err(Stop::Failed(with(e))),
    };
    if record.tx_id != meta.tx_id || record.seq != meta.seq || record.intent.branch != branch {
        return Err(Stop::Failed(with(
            CoreError::new(
                "REPLAY_FAILED",
                format!(
                    "record {} at seq {} does not belong to branch {branch:?}",
                    meta.tx_id, meta.seq
                ),
            )
            .with_details(json!({ "txId": meta.tx_id, "branch": branch,
                                  "recordBranch": record.intent.branch })),
        )));
    }
    Ok((record, partial))
}

/// Upcasts, replays and stores one record; returns the head after it (its partial mark, arch
/// D39, `crate::partial`; its basis, moved to the snapshot of its own state this writes every
/// [`SNAPSHOT_EVERY`] seqs; the watermark `h` has, read in this transaction) and the
/// committed tx as the follow stream serves it ([`ServedTx`]: a newer record's stored intent
/// and diff). A newer record is read and replayed tolerantly: what its read or replay left
/// out (an op that did not decode or did not apply) marks the branch partial from it, and the
/// import goes on.
pub(super) fn one(
    ctx: &mut Ctx,
    branch: &str,
    h: &Head,
    slice: &SegRef,
    bytes: &[u8],
    meta: &crate::chain::RecMeta,
) -> Result<(Head, ServedTx), Stop> {
    let txn = ctx.txn;
    let with = |mut e: CoreError| {
        if let serde_json::Value::Object(map) = &mut e.details {
            map.insert("seq".into(), json!(meta.seq));
            map.insert("segment".into(), json!(slice.hash()));
        }
        e
    };
    let (record, read_left) = read_partial(branch, slice, bytes, meta)?;
    let (applied, skipped) = db::apply_record(&h.project, &record, read_left.as_ref())
        .map_err(|e| Stop::Failed(with(e)))?;
    // Stored in the record's op indices; the decoded tx pairs it with the ops it decoded.
    let dropped = read_left
        .as_ref()
        .map(|p| p.dropped.clone())
        .unwrap_or_default();
    let read = earliest(h.read, read_left.clone().map(Mark::from));
    let partial = earliest(
        h.partial,
        db::left_out(read_left, &record, &skipped).map(Mark::from),
    );
    let version = serde_json::from_slice::<Version>(bytes)
        .map(|v| v.schema_version)
        .unwrap_or(record.schema_version);
    db::insert_imported(
        txn,
        branch,
        &record,
        bytes,
        &meta.tx_hash,
        version,
        Some(&applied.diff),
        slice.header().epoch,
    )?;
    super::branches::fold(ctx, branch, meta.seq, &record, &meta.tx_hash, &h.project)?;
    // No state-derived output from a partial state (`crate::partial`).
    let mut basis = h.basis.clone();
    if meta.seq.is_multiple_of(SNAPSHOT_EVERY) && partial.is_none() {
        txn.execute(
            "DELETE FROM snapshots WHERE branch = ?1 AND seq = ?2",
            params![branch, to_i64(meta.seq)?],
        )
        .map_err(StoreError::from)?;
        let hash = db::insert_snapshot(txn, branch, meta.seq, &applied.project)?;
        basis = basis.restarted(meta.seq, hash);
    }
    ctx.added(&meta.tx_id, &meta.tx_hash);
    // As `db::committed` serves the row it stored: the record's own intent and the diff column.
    let stored = (version > SCHEMA_VERSION)
        .then(|| {
            let mut v: serde_json::Value = serde_json::from_slice(bytes).ok()?;
            let diff = serde_json::to_value(&applied.diff).ok()?;
            v.get_mut("intent").map(|tx| (tx.take(), diff))
        })
        .flatten();
    let tx = CommittedTx {
        rev: meta.seq,
        link: db::committed_link(&record).map_err(StoreError::from)?,
        tx: record.intent,
        diff: fin_core::upgrade::decoded_diff(applied.diff, &dropped),
        bindings: record.bindings,
        min_schema_version: fin_core::upgrade::served_floor(
            record.schema_version,
            record.min_schema_version,
        ),
    };
    let head = Head {
        rev: meta.seq,
        tip: Some(meta.tx_hash.clone()),
        project: applied.project,
        partial,
        read,
        basis,
        seen: h.seen,
    };
    Ok((head, ServedTx::new(tx, stored)))
}

/// Records `s` in `segments` if its last record is in the DB with the same hash.
pub(super) fn record_segment(ctx: &Ctx, branch: &str, s: &SegRef) -> Result<(), StoreError> {
    let seg = s.segment();
    let h = &seg.header;
    let Some(last) = seg.records.last() else {
        return Ok(());
    };
    let stored: Option<String> = ctx
        .txn
        .query_row(
            "SELECT tx_hash FROM txs WHERE branch = ?1 AND seq = ?2",
            params![branch, to_i64(h.last_seq)?],
            |r| r.get(0),
        )
        .ok();
    if stored.as_deref() != Some(hash_bytes(last).as_str()) {
        return Ok(());
    }
    let Some(name) =
        hash12(&seg.hash).and_then(|x| SegmentName::new(h.epoch, h.first_seq, h.last_seq, x))
    else {
        return Ok(());
    };
    // A pack carries records other servers may have written: never this server's own.
    let state = if ctx.own.contains(&h.writer_id) && !h.pack {
        "exported"
    } else {
        "imported"
    };
    let added = ctx.txn.execute(
        "INSERT INTO segments (branch, hash, name, epoch, first_seq, last_seq, pack, replaces, state)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9) ON CONFLICT(hash) DO NOTHING",
        params![
            branch,
            seg.hash,
            name.to_string(),
            to_i64(h.epoch)?,
            to_i64(h.first_seq)?,
            to_i64(h.last_seq)?,
            h.pack,
            serde_json::to_string(&h.replaces)?,
            state
        ],
    )?;
    // Who wrote it: a lost segment is re-written only under its writer's id (`export::restore`).
    if added > 0 && !ctx.own.contains(&h.writer_id) {
        crate::history::note_segment_writer(ctx.txn, &h.writer_id)?;
    }
    Ok(())
}

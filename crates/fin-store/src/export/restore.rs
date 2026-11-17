//! Re-writing segments that vanished from the project folder (SYNC-2; sub-project 4 spec
//! §3.4 "Missing segments").
//!
//! A segment the chain still needs (the import's `waiting`: a predecessor that no present
//! file or pack holds) can vanish from the folder: deleted by hand, lost by a sync client,
//! dropped by restoring an older copy of the folder. Every other server then waits for it
//! for good, and one that takes the lease over stays `CATCHING_UP`. So the lease holder
//! (also while `CATCHING_UP` after an acquisition, but not under a fork, a conflict copy, a
//! newer format or an import error) re-writes each one its database still holds:
//! - its `segments` row (not a pack: a pack's originals are written instead, once the
//!   chain waits for them) and every `txs` row it covers;
//! - encoded as export encodes (`createdAt` is the records' latest `committedAt`), with each
//!   candidate writer id (this server's ids, then the writers of the branch's present
//!   segments) and each candidate predecessor (the segments ending just before it), until
//!   the hash and name are the row's. The file is then the lost one, byte for byte; nothing
//!   else is ever written, so a wrong guess fails and never writes another file;
//! - written with `write_once` behind a full lease check, then read back. A segment this
//!   store cannot reproduce is tried again only with a writer id it has not tried.
//!
//! On a sync folder a segment is re-written only once the import has waited for it for
//! [`crate::status::missing_after`] (10 min): its client may still be delivering it, and a
//! file written on two devices at once can come back as a conflict copy. Elsewhere at once:
//! the holder read the file back when it wrote it, so a missing one is gone.
//!
//! Status lists what was re-written in `SEGMENTS_MISSING` for [`SHOWN_FOR`].

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use rusqlite::{Connection, OptionalExtension, params};

use super::prepare::Prep;
use super::{Fence, Row, segments_root};
use crate::db::{to_i64, to_u64};
use crate::import::ReadOnlyReason;
use crate::reserved::no_links;
use crate::tick::StoreAccess;
use crate::{Store, StoreError, fsio, history};

/// How long a re-written segment stays listed in `SEGMENTS_MISSING`.
pub(crate) const SHOWN_FOR: Duration = Duration::from_secs(24 * 3600);

/// What the re-writes did, held by the export state.
#[derive(Debug, Default)]
pub(crate) struct RestoreState {
    /// Re-written segment names, and when.
    pub(crate) restored: Vec<(String, Instant)>,
    /// Hashes this store cannot reproduce at all (no row, a pack, records missing): never
    /// tried again.
    given_up: BTreeSet<String>,
    /// Hashes no writer id tried so far reproduces, with those ids: tried again only with a
    /// new candidate (a segment of another writer appeared).
    tried: BTreeMap<String, BTreeSet<String>>,
}

/// What [`reproduce`] found.
enum Found {
    Job(Job),
    /// Not with these writer ids.
    Tried(Vec<String>),
    /// Never: nothing to reproduce it from.
    Never,
}

/// One segment to write again.
struct Job {
    dir: PathBuf,
    name: String,
    bytes: Vec<u8>,
}

/// Re-writes the missing segments this store can reproduce (module docs). The store lock is
/// taken around planning and noting, never across the folder I/O. `None` when the store went
/// away; `Err` only for DB failures.
pub(super) fn restore_with<A: StoreAccess>(
    access: &mut A,
    now: Instant,
) -> Result<Option<()>, StoreError> {
    let Some(planned) = access.with(|s| plan(s, now)) else {
        return Ok(None);
    };
    let Some((fence, jobs)) = planned? else {
        return Ok(Some(()));
    };
    let mut done = vec![];
    for job in jobs {
        if fence.check().is_err() {
            break;
        }
        if write(&job) {
            done.push(job.name);
        }
    }
    Ok(access.with(|s| {
        let r = &mut s.export.restore;
        r.restored
            .retain(|(_, at)| now.saturating_duration_since(*at) < SHOWN_FOR);
        r.restored.extend(done.into_iter().map(|n| (n, now)));
    }))
}

/// Under the lock: the segments to write, with the fence to write them behind; `None` when
/// there is nothing to do or this store may not write.
fn plan(store: &mut Store, now: Instant) -> Result<Option<(Fence, Vec<Job>)>, StoreError> {
    let writable = matches!(store.read_only(), None | Some(ReadOnlyReason::CatchingUp));
    if !writable || !store.holding() {
        return Ok(None);
    }
    let kind = store.storage_kind();
    let after = if kind.is_sync() {
        crate::status::missing_after(kind)
    } else {
        Duration::ZERO
    };
    let mut waiting: Vec<String> = store
        .follow
        .waiting_for(now)
        .filter(|(h, waited)| *waited >= after && !store.export.restore.given_up.contains(*h))
        .map(|(h, _)| h.to_string())
        .collect();
    waiting.sort();
    if waiting.is_empty() {
        return Ok(None);
    }
    let mut jobs = vec![];
    for hash in waiting {
        match reproduce(store, &hash)? {
            Found::Job(job) => jobs.push(job),
            Found::Tried(ids) => {
                let r = &mut store.export.restore;
                r.tried.entry(hash).or_default().extend(ids);
            }
            Found::Never => {
                store.export.restore.given_up.insert(hash);
            }
        }
    }
    Ok((!jobs.is_empty()).then(|| (store.export.lease.fence(), jobs)))
}

/// The bytes of the segment `hash` as it was written, when the database can reproduce them
/// with a writer id not tried before.
fn reproduce(store: &Store, hash: &str) -> Result<Found, StoreError> {
    let conn = &store.conn;
    let row: Option<(String, String, i64, i64, bool)> = conn
        .query_row(
            "SELECT branch, name, first_seq, last_seq, pack FROM segments WHERE hash = ?1",
            [hash],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let Some((branch, name, first, last, false)) = row else {
        return Ok(Found::Never);
    };
    let tried = store.export.restore.tried.get(hash);
    let mut writers: Vec<String> = vec![];
    let candidates = std::iter::once(store.server_id.clone())
        .chain(history::server_ids(conn)?)
        .chain(
            store
                .import
                .segrefs()
                .filter(|s| s.header().branch == branch)
                .map(|s| s.header().writer_id.clone()),
        );
    for id in candidates {
        if !writers.contains(&id) && !tried.is_some_and(|t| t.contains(&id)) {
            writers.push(id);
        }
    }
    if writers.is_empty() {
        return Ok(Found::Tried(writers));
    }
    let (first, last) = (to_u64(first)?, to_u64(last)?);
    let rows = records(conn, &branch, first, last)?;
    if rows.len() as u64 != last.saturating_sub(first) + 1 {
        return Ok(Found::Never);
    }
    // A branch without its `branch` record in the index cannot be encoded.
    let Ok(prep) = Prep::of(store, &branch, first) else {
        return Ok(Found::Never);
    };
    for prev in predecessors(conn, &branch, first)? {
        for writer in &writers {
            let encoded =
                prep.clone()
                    .restoring(writer)
                    .encode(&branch, &rows, u64::MAX, prev.clone());
            let Ok(a) = encoded else {
                continue;
            };
            if a.hash == hash && a.name == name && a.last_seq == last {
                return Ok(Found::Job(Job {
                    dir: segments_root(&store.project_dir).join(&branch),
                    name,
                    bytes: a.bytes,
                }));
            }
        }
    }
    Ok(Found::Tried(writers))
}

/// The `txs` rows of `branch` from `first` to `last`, in seq order.
fn records(conn: &Connection, branch: &str, first: u64, last: u64) -> Result<Vec<Row>, StoreError> {
    let mut stmt = conn.prepare(
        "SELECT seq, record_bytes, tx_hash, schema_version, epoch, committed_at, tx_id FROM txs
         WHERE branch = ?1 AND seq BETWEEN ?2 AND ?3 ORDER BY seq",
    )?;
    let rows = stmt.query_map(params![branch, to_i64(first)?, to_i64(last)?], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, Vec<u8>>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, u32>(3)?,
            r.get::<_, i64>(4)?,
            r.get::<_, i64>(5)?,
            r.get::<_, String>(6)?,
        ))
    })?;
    let mut out = vec![];
    for row in rows {
        let (seq, bytes, tx_hash, schema_version, epoch, committed_at, tx_id) = row?;
        out.push(Row {
            seq: to_u64(seq)?,
            tx_id,
            bytes,
            tx_hash,
            schema_version,
            epoch: to_u64(epoch)?,
            committed_at,
        });
    }
    Ok(out)
}

/// The `prevSegmentHash` the segment starting at `first` may have been written with: `None`
/// at the branch's start, else every known segment ending just before it.
fn predecessors(
    conn: &Connection,
    branch: &str,
    first: u64,
) -> Result<Vec<Option<String>>, StoreError> {
    let before: i64 = conn.query_row(
        "SELECT COUNT(*) FROM txs WHERE branch = ?1 AND seq < ?2",
        params![branch, to_i64(first)?],
        |r| r.get(0),
    )?;
    if before == 0 {
        return Ok(vec![None]);
    }
    let mut stmt = conn.prepare(
        "SELECT hash FROM segments WHERE branch = ?1 AND last_seq = ?2 ORDER BY pack, hash",
    )?;
    let hashes = stmt
        .query_map(params![branch, to_i64(first - 1)?], |r| {
            r.get::<_, String>(0)
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(hashes.into_iter().map(Some).collect())
}

/// Writes `job` once (never replacing), never through a link, and reads it back: whether the
/// folder now holds exactly its bytes. `.finisher/segments` itself is never created.
fn write(job: &Job) -> bool {
    let root = job.dir.parent().map(PathBuf::from).unwrap_or_default();
    if !root.is_dir() {
        return false;
    }
    let made = no_links(&job.dir)
        .and_then(|()| fs::create_dir_all(&job.dir))
        .and_then(|()| no_links(&job.dir));
    if made.is_err() {
        return false;
    }
    // `AlreadyExists` (it arrived meanwhile) and a failed directory fsync both end in the
    // read-back.
    let _ = fsio::write_once(&job.dir, &job.name, &job.bytes);
    fsio::read_uncached(&job.dir.join(&job.name)).is_ok_and(|b| b == job.bytes)
}

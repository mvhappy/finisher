//! Re-writing segments that vanished from the project folder (SYNC-2; sub-project 4 spec
//! §3.4 "Missing segments").
//!
//! A segment the chain still needs (the import's `waiting`: a predecessor that no present
//! file or pack holds) can vanish from the folder: deleted by hand, lost by a sync client,
//! dropped by restoring an older copy of the folder. Every other server then waits for it
//! for good, and one that takes the lease over stays `CATCHING_UP`. So the lease holder
//! (also while `CATCHING_UP` after an acquisition, but not under a fork, a conflict copy, a
//! newer format or an import error) re-writes each one its database still holds:
//! - its `segments` row, or, for an original a compaction replaced, the row of the pack that
//!   names it in `replaces` (a server that imported only the pack has no row of the
//!   original; the pack is written back, which the chain resolves the original through), and
//!   every `txs` row it covers;
//! - encoded as export (a segment) or compaction (a pack) encodes; both are deterministic
//!   (`createdAt` is the records' latest `committedAt`), with each candidate writer id (this
//!   server's ids, the writers of the segments it imported, `meta` `segmentWriters`, then
//!   those of the present segments) and each candidate predecessor (the segments ending just before it), until
//!   the hash and name are the row's. The file is then the lost one, byte for byte; nothing
//!   else is ever written, so a wrong guess fails and never writes another file;
//! - written with `write_once` behind a full check of its own branch's lease (leases are
//!   per branch: a branch lost since the plan writes nothing, the others go on), then read
//!   back. A segment this store cannot reproduce is tried again only with a writer id it has
//!   not tried.
//!
//! A segment is re-written only once the import has waited for it for the directory-cache
//! window ([`crate::Store::dir_cache`]: 10 s; 65 s on a macOS network share; a Linux NFS
//! mount's directory attribute timeout plus 5 s): a listing may not show a new file for that
//! long, and a compaction's pack that the listing does not
//! show yet makes the originals it deleted look missing. On a sync folder only after
//! [`crate::status::missing_after`] (10 min): its client may still be delivering the file,
//! and a file written on two devices at once can come back as a conflict copy.
//!
//! Status lists what was re-written in `SEGMENTS_MISSING` for [`SHOWN_FOR`].

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rusqlite::{Connection, OptionalExtension, params};

use super::prepare::Prep;
use super::{Fence, Row};
use crate::db::{to_i64, to_u64};
use crate::folder::{FolderKey, ReadHow, SegmentStore};
use crate::import::ReadOnlyReason;
use crate::segment::Replaced;
use crate::tick::StoreAccess;
use crate::{Store, StoreError, history};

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

/// One segment to write again, behind its branch's fence.
struct Job {
    fence: Fence,
    folder: Arc<dyn SegmentStore>,
    dir: FolderKey,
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
    let Some((twin, jobs)) = planned? else {
        return Ok(Some(()));
    };
    #[cfg(any(test, feature = "test-hooks"))]
    let Some(hooks) = access.with(|s| s.phase.hooks.clone()) else {
        return Ok(None);
    };
    let mut done = vec![];
    for job in jobs {
        #[cfg(any(test, feature = "test-hooks"))]
        hooks.at(crate::tick::hooks::TickPoint::RestoreWrite);
        // No twin marked since (#523), and the fence of the segment's own branch: leases are
        // per branch, so another branch's lease says nothing of this one (spec 4 §4.9.3).
        if twin.marked() {
            break;
        }
        if job.fence.check().is_err() {
            continue;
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

/// Under the lock: the segments to write, each with its branch's fence to write it behind;
/// `None` when there is nothing to do or this store may not write.
fn plan(
    store: &mut Store,
    now: Instant,
) -> Result<Option<(crate::devices::TwinMark, Vec<Job>)>, StoreError> {
    let writable = matches!(
        store.main_read_only(),
        None | Some(ReadOnlyReason::CatchingUp)
    );
    if !writable || !store.holding() {
        return Ok(None);
    }
    let kind = store.storage_kind();
    let after = if kind.is_sync() {
        crate::status::missing_after(kind, store.dir_cache().window)
    } else {
        store.dir_cache().window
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
            // A branch read-only by its subtree, or whose lease this server does not hold,
            // writes nothing (`crate::scope`; spec 4 §4.9.3).
            Found::Job(job)
                if job
                    .dir
                    .name()
                    .is_some_and(|b| store.import.scopes.contains_key(b) || !store.holds(b)) => {}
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
    Ok((!jobs.is_empty()).then(|| (store.twin_mark(), jobs)))
}

/// A lost file as the database knows it: its own `segments` row, or, for an original a
/// compaction replaced (a server that imported only the pack has no row of it), the row of
/// the pack that names it in `replaces`.
struct Lost {
    branch: String,
    name: String,
    hash: String,
    first: u64,
    last: u64,
    epoch: u64,
    /// The pack's `replaces`; `None` for a plain segment.
    replaces: Option<Vec<Replaced>>,
}

/// The [`Lost`] file the chain's wait for `hash` is about.
fn lost(conn: &Connection, hash: &str) -> Result<Option<Lost>, StoreError> {
    type RowT = (String, String, String, i64, i64, i64, bool, String);
    let select =
        "SELECT branch, name, hash, first_seq, last_seq, epoch, pack, replaces FROM segments";
    let get = |r: &rusqlite::Row<'_>| -> rusqlite::Result<RowT> {
        Ok((
            r.get(0)?,
            r.get(1)?,
            r.get(2)?,
            r.get(3)?,
            r.get(4)?,
            r.get(5)?,
            r.get(6)?,
            r.get(7)?,
        ))
    };
    let mut found: Vec<RowT> = conn
        .query_row(&format!("{select} WHERE hash = ?1"), [hash], get)
        .optional()?
        .into_iter()
        .collect();
    if found.is_empty() {
        let mut stmt = conn.prepare(&format!(
            "{select} WHERE pack = 1 AND instr(replaces, ?1) > 0 ORDER BY hash"
        ))?;
        found = stmt.query_map([hash], get)?.collect::<Result<_, _>>()?;
    }
    for (branch, name, row_hash, first, last, epoch, pack, replaces) in found {
        let replaces = if pack {
            let r: Vec<Replaced> = serde_json::from_str(&replaces)?;
            if row_hash != hash && !r.iter().any(|x| x.hash == hash) {
                continue;
            }
            Some(r)
        } else {
            None
        };
        return Ok(Some(Lost {
            branch,
            name,
            hash: row_hash,
            first: to_u64(first)?,
            last: to_u64(last)?,
            epoch: to_u64(epoch)?,
            replaces,
        }));
    }
    Ok(None)
}

/// The bytes of the file the chain's wait for `hash` is about ([`lost`]), as it was written,
/// when the database can reproduce them with a writer id not tried before.
fn reproduce(store: &Store, hash: &str) -> Result<Found, StoreError> {
    let conn = &store.conn;
    let Some(l) = lost(conn, hash)? else {
        return Ok(Found::Never);
    };
    let tried = store.export.restore.tried.get(hash);
    let mut writers: Vec<String> = vec![];
    // Device hashes (spec 4 §4.9.2 "Privacy"): this server's current one first, then those of
    // its earlier ids.
    let own = |id: String| crate::devices::device_hash(&store.project_id, &id);
    let candidates = std::iter::once(own(store.server_id.clone()))
        .chain(history::server_ids(conn)?.into_iter().map(own))
        .chain(history::segment_writers(conn)?.into_iter().rev())
        .chain(store.import.segrefs().map(|s| s.header().writer_id.clone()));
    for id in candidates {
        if !writers.contains(&id) && !tried.is_some_and(|t| t.contains(&id)) {
            writers.push(id);
        }
    }
    if writers.is_empty() {
        return Ok(Found::Tried(writers));
    }
    let rows = records(conn, &l.branch, l.first, l.last)?;
    if rows.len() as u64 != l.last.saturating_sub(l.first) + 1 {
        return Ok(Found::Never);
    }
    // A branch without its `branch` record in the index cannot be encoded.
    let Ok(prep) = Prep::of(store, &l.branch, l.first) else {
        return Ok(Found::Never);
    };
    for prev in predecessors(conn, &l.branch, l.first)? {
        for writer in &writers {
            let p = prep.clone().restoring(writer);
            let encoded = match &l.replaces {
                Some(r) => p.encode_pack(&l.branch, &rows, l.epoch, prev.clone(), r.clone()),
                None => p
                    .encode_as_written(&l.branch, &rows, u64::MAX, prev.clone())
                    .ok()
                    .filter(|a| a.last_seq == l.last)
                    .map(|a| (a.name, a.bytes, a.hash)),
            };
            if let Some((name, bytes, h)) = encoded
                && h == l.hash
                && name == l.name
            {
                return Ok(Found::Job(Job {
                    fence: store.export.leases.fence(&l.branch),
                    folder: store.folder.clone(),
                    dir: FolderKey::segments(&l.branch)?,
                    name,
                    bytes,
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
    let folder = job.folder.as_ref();
    let dirs = std::slice::from_ref(&job.dir);
    if !folder.is_dir(&FolderKey::segments_root()) {
        return false;
    }
    let made = folder
        .validate(dirs)
        .and_then(|()| folder.make_dir(&job.dir))
        .and_then(|()| folder.validate(dirs));
    if made.is_err() {
        return false;
    }
    let Ok(key) = job.dir.child(&job.name) else {
        return false;
    };
    // `AlreadyExists` (it arrived meanwhile) and a failed directory fsync both end in the
    // read-back.
    let _ = folder.put_once(&key, &job.bytes);
    folder
        .read(&key, ReadHow::Uncached)
        .is_ok_and(|b| b == job.bytes)
}

//! Cleanup (Gitea #48, spec §3.9 "Cleanup"): what a compaction leaves behind that no phase
//! ever finishes, removed by the lease holder like every other compaction delete.
//!
//! - **Abandoned manifests.** A manifest this server abandoned stays for one more grace
//!   period ([`super::grace`], the longer of this folder's and the writer's), counted on the
//!   lease clock from the first poll that, holding the lease, saw it abandoned. Then it is
//!   checked once more, afresh, as phase 2 checks it (one that now checks out is finished as
//!   usual); if it still contradicts the folder, the manifest file alone is removed (fenced,
//!   with the store). Removing a manifest deletes no history: it only drops a plan, and the
//!   packs it named become orphans (below). A manifest invalid for its names or lists is not
//!   checked again; one of another project, a newer format or another magic is never
//!   removed ([`super::manifest::Manifest::removable`]).
//! - **Orphan packs.** A pack that no manifest in `compaction/` names, whose replaced
//!   segments are all present (a crash between the packs and the manifest; a manifest
//!   removed above), duplicates them. Once it has been an orphan for a grace period of this
//!   folder's kind (24 h on a sync folder: a manifest written on another machine may still
//!   be on its way), a fresh read of its branch must show: no manifest in `compaction/` that
//!   is unread, unreadable or names it; the pack verified, not set aside, every record
//!   exported; every segment it replaces present, not a pack, not set aside, and holding the
//!   pack's records byte for byte; and the branch resolving to the same verdicts without it,
//!   for a fresh reader and for this database ([`super::finish::verdict_changes`]). Then,
//!   with the store, the originals get `segments` rows (a server that applied the range
//!   through the pack before they were listed has none, and export chains from a known row
//!   ending right before its first record), and only with a non-pack row ending at the
//!   pack's last seq is the pack deleted (a full lease check first, at its epoch), then its
//!   row: a crash between the two leaves a stale pack row that an original's row outranks.
//!   A pack whose replaced segments are not all present (a finished compaction, here or on
//!   another machine) is never an orphan.
//!   An orphan kept (a check not met, a delete that failed) is looked at again after
//!   [`RETRY`], and parked once the leases a look needs are not held (`super::park`).
//!
//! A manifest whose packs have not all arrived a grace period after it was listed, while
//! every segment it replaces is here, is abandoned (`super::state::PACKS_NEVER_ARRIVED`):
//! its packs were deleted as orphans before it came (it arrived later than the grace
//! period), so it could never finish, and it must not block phase 1 of its branch. It is then
//! removed like any abandoned manifest.
//!
//! Safe against a compaction on another machine of a synced folder: its manifest names its
//! packs, so they are never orphans while it is in the folder, and the grace covers a
//! manifest that arrives after its packs; its phase 2 deletes originals only while the
//! packs are present, and an orphan is deleted only while every original is present, both
//! on fresh reads a grace period after the other side's files arrived (the assumption phase
//! 2 rests on too: a sync client delivers within the grace).

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use super::manifest::{self, Manifest};
use super::park::{self, Listing, Park, Waits};
use super::planned::{Planned, Point};
use super::state::{self, State};
use super::view::{self, Scanned, View};
use super::{Fence, REPLAN, RETRY, Step, finish};
use rusqlite::{OptionalExtension, params};

use crate::chain::{Known, SegRef};
use crate::db::{hash_bytes, to_i64};
use crate::folder::{FolderKey, SegmentStore};
use crate::names::ManifestName;
use crate::storage_kind::StorageKind;
use crate::{Store, StoreAccess, StoreError};

/// A pack no manifest names (module docs).
pub(crate) struct Orphan {
    branch: String,
    name: String,
    epoch: u64,
    since: Instant,
    retry_at: Option<Instant>,
    /// Its branch's listing as the last import read it (`super::park::orphan_listing`).
    listing: u64,
    /// Kept, it waits for its branch to change (`super::park`).
    parked: Option<Park>,
}

impl Orphan {
    /// Its listing as its park watches it.
    fn watched(&self) -> Option<Listing> {
        Some(Listing::of(self.listing))
    }
}

/// Notes the orphan packs among the last import's segments, after the manifests are noted
/// (with the store). A manifest that cannot be read may name any pack: then none is one.
pub(super) fn note_orphans(store: &mut Store, now: Instant) {
    let seen = &store.compact.seen;
    if seen.values().any(|s| s.manifest.is_none()) {
        store.compact.orphans.clear();
        return;
    }
    let named: HashSet<(&str, &str)> = seen
        .values()
        .filter_map(|s| s.manifest.as_ref())
        .flat_map(|m| m.packs.iter().map(|p| (m.branch.as_str(), p.as_str())))
        .collect();
    let present: HashSet<&str> = store.import.segrefs().map(|s| s.hash()).collect();
    let mut listings: HashMap<String, u64> = HashMap::new();
    let mut next = HashMap::new();
    for s in store.import.segrefs().filter(|s| s.header().pack) {
        let h = s.header();
        let Some(name) = view::seg_name(s) else {
            continue;
        };
        if named.contains(&(h.branch.as_str(), name.as_str()))
            || !h.replaces.iter().all(|r| present.contains(r.hash.as_str()))
        {
            continue;
        }
        let old = store.compact.orphans.get(s.hash());
        let listing = *listings
            .entry(h.branch.clone())
            .or_insert_with(|| park::orphan_listing(store, &h.branch));
        next.insert(
            s.hash().to_string(),
            Orphan {
                branch: h.branch.clone(),
                name,
                epoch: h.epoch,
                since: old.map_or(now, |o| o.since),
                retry_at: old.and_then(|o| o.retry_at),
                listing,
                parked: old.and_then(|o| o.parked.clone()),
            },
        );
    }
    store.compact.orphans = next;
}

/// The branches with an orphan pack past its grace period (and its retry time).
pub(super) fn orphan_branches(store: &Store, now: Instant) -> Vec<String> {
    let grace = state::grace_of(store, None);
    let mut v: Vec<String> = store
        .compact
        .orphans
        .values()
        .filter(|o| now.saturating_duration_since(o.since) >= grace)
        .filter(|o| o.retry_at.is_none_or(|t| now >= t))
        .filter(|o| !park::parked(store, o.parked.as_ref(), &o.branch, o.watched(), now))
        .filter(|o| super::phased::takeable(store, &o.branch))
        .map(|o| o.branch.clone())
        .collect();
    v.sort();
    v.dedup();
    v
}

/// The abandoned manifests this server may remove now: abandoned for a grace period, and
/// [`Manifest::removable`].
pub(super) fn expired(store: &Store, now: Instant) -> Vec<(ManifestName, Manifest)> {
    store
        .compact
        .seen
        .iter()
        .filter_map(|(n, s)| {
            let m = s.manifest.as_ref()?;
            let due = matches!(s.state, State::Abandoned(_))
                && m.removable(&store.project_id)
                && s.abandoned_at.is_some_and(|t| {
                    now.saturating_duration_since(t) >= state::grace_of(store, Some(m))
                })
                && s.retry_at.is_none_or(|t| now >= t)
                && super::phased::takeable(store, &m.branch);
            due.then(|| (n.clone(), m.clone()))
        })
        .collect()
}

/// The last check of abandoned manifest `name` and, if it still does not check out, its
/// removal through `access`. `Done(true)`: it checked out and phase 2 finished it;
/// `Done(false)`: the manifest file is removed. `None`: `access` lost the store.
pub(super) fn remove_abandoned<A: StoreAccess>(
    access: &mut A,
    planned: &Planned,
    name: &ManifestName,
    m: &Manifest,
    deleted: &mut u32,
) -> Result<Option<Step<bool>>, StoreError> {
    let (project_id, folder) = with!(access, |s| (s.project_id.clone(), s.folder.clone()));
    let folder = folder.as_ref();
    if m.invalid(&project_id).is_none() {
        match finish::run(access, planned, name, m, deleted)? {
            None => return Ok(None),
            Some(Step::Abandon(_)) => {}
            Some(Step::Done(())) => return Ok(Some(Step::Done(true))),
            // Its packs are missing and every segment it replaces is here: it still can
            // never finish (`state::PACKS_NEVER_ARRIVED`).
            Some(Step::Wait(_)) if never_arrived(folder, m) => {}
            Some(other) => return Ok(Some(map(other))),
        }
    }
    let dir = FolderKey::compaction();
    let key = dir.child(&name.to_string())?;
    // Only the lease, never the manifest's epoch: removing a plan deletes no history.
    if let Fence::Lost(why) = planned.check(0) {
        return Ok(Some(Step::Stopped(why)));
    }
    match manifest::read(folder, &key) {
        manifest::Read::Ok(again) if again == *m => {}
        manifest::Read::Ok(_) => return Ok(Some(Step::Wait("the manifest changed".into()))),
        manifest::Read::Gone => return Ok(Some(Step::Gone)),
        manifest::Read::Unreadable(why) => return Ok(Some(Step::Wait(why))),
    }
    planned.at(Point::CompactDelete);
    if let Err(step) = with!(access, |s| finish::delete_now(
        s, planned, 0, &dir, &key, false
    ))? {
        return Ok(Some(map(step)));
    }
    let _ = folder.sync_dir(&dir);
    Ok(Some(Step::Done(false)))
}

/// Whether `m`'s packs are not all in the folder while every segment it replaces is.
fn never_arrived(folder: &dyn SegmentStore, m: &Manifest) -> bool {
    if !crate::scan::valid_branch(&m.branch) {
        return false;
    }
    let Ok(dir) = FolderKey::segments(&m.branch) else {
        return false;
    };
    let present = state::present_files(folder, &dir);
    !m.packs.iter().all(|p| present.contains(p)) && m.replaced.iter().all(|r| present.contains(r))
}

/// A step that is not `Done` as a step of another result.
fn map<T, U>(step: Step<T>) -> Step<U> {
    match step {
        Step::Done(_) => unreachable!("mapped steps are never done"),
        Step::Wait(w) => Step::Wait(w),
        Step::Abandon(w) => Step::Abandon(w),
        Step::Stopped(w) => Step::Stopped(w),
        Step::Overtaken => Step::Overtaken,
        Step::Gone => Step::Gone,
    }
}

/// A pack to delete: its name, epoch and last seq, and the segments it replaces.
struct Doomed {
    name: String,
    epoch: u64,
    last_seq: u64,
    originals: Vec<SegRef>,
}

/// What the check with the store hands the deletes: the view, the packs to delete, and what
/// the verdicts are resolved with.
type ToDelete = (View, Vec<Doomed>, StorageKind, Known);

/// Deletes the due orphan packs of `branch` that a fresh read shows are duplicates (module
/// docs), through `access`. `Done`: whatever was due is deleted or kept for now. `deleted`
/// counts the packs deleted. `None`: `access` lost the store.
pub(super) fn orphans<A: StoreAccess>(
    access: &mut A,
    planned: &Planned,
    branch: &str,
    now: Instant,
    deleted: &mut u32,
) -> Result<Option<Step<()>>, StoreError> {
    let vplan = with!(access, |s| view::plan(s, branch))?;
    let folder = vplan.folder();
    let dir = FolderKey::compaction();
    if let Fence::Lost(why) = planned.check(0) {
        return Ok(Some(Step::Stopped(why)));
    }
    let scanned = match vplan.scan() {
        Ok(s) => s,
        Err(why) => return Ok(Some(Step::Wait(why))),
    };
    // The manifests now, after the branch was read: one that arrived meanwhile is read by
    // the next run before anything it may name is deleted.
    let listed = match manifest::list(folder.as_ref()) {
        Ok(l) => l,
        Err(e) => {
            return Ok(Some(Step::Wait(format!(
                "cannot list {}: {e}",
                folder.describe(&dir).display()
            ))));
        }
    };
    planned.at(Point::CompactRead);
    let checked = with!(access, |s| check_now(
        s, planned, branch, scanned, &listed, now
    ))?;
    let (v, packs, kind, ours) = match checked {
        Ok(c) => c,
        Err(step) => return Ok(Some(step)),
    };
    if packs.is_empty() {
        return Ok(Some(Step::Done(())));
    }
    let names: Vec<String> = packs.iter().map(|d| d.name.clone()).collect();
    if finish::verdict_changes(kind, &v, &names, ours).is_some() {
        // Something resolves through them: they are not duplicates; kept, looked at later.
        with!(access, |s| keep_until(s, branch, now + REPLAN));
        return Ok(Some(Step::Done(())));
    }
    for d in &packs {
        planned.at(Point::CompactDelete);
        if let Fence::Lost(why) = planned.check_in(branch, d.epoch) {
            return Ok(Some(Step::Stopped(why)));
        }
        let key = v.seg_dir.child(&d.name)?;
        let hash = v.by_name.get(&d.name).map(|s| s.hash().to_string());
        let gone = with!(access, |s| -> Result<_, StoreError> {
            if !planned.fresh(s) {
                return Ok(Err(Step::Overtaken));
            }
            // Export chains a new segment from a known row ending at the seq before it: the
            // originals' rows go in first (a server that applied the range through the pack
            // has none), so the chain stays valid at every step, a crash between the file's
            // and the row's delete included (an original row wins over a pack's).
            if !record_originals(s, branch, d)? {
                return Ok(Ok(false));
            }
            let r = finish::delete_now(s, planned, d.epoch, &v.seg_dir, &key, false)?;
            if let (Ok(_), Some(h)) = (&r, &hash) {
                super::hit(s, super::CompactFail::AfterOrphanDelete)?;
                s.conn
                    .execute("DELETE FROM segments WHERE hash = ?1 AND pack = 1", [h])?;
                s.compact.orphans.remove(h);
            }
            Ok(r)
        })?;
        match gone {
            Ok(true) => *deleted += 1,
            Ok(false) => {}
            Err(step) => return Ok(Some(step)),
        }
    }
    if *deleted > 0
        && let Err(e) = v.folder.sync_dir(&v.seg_dir)
    {
        return Ok(Some(Step::Wait(format!(
            "cannot sync {}: {e}",
            v.folder.describe(&v.seg_dir).display()
        ))));
    }
    Ok(Some(Step::Done(())))
}

/// Records a `segments` row for each of `d`'s originals whose last record this database
/// holds with the same hash (as import records a segment). Whether a non-pack row of
/// `branch` now ends at the pack's last seq: otherwise the pack is kept.
fn record_originals(store: &Store, branch: &str, d: &Doomed) -> Result<bool, StoreError> {
    let txn = store.conn.unchecked_transaction()?;
    let own = crate::devices::own_hashes(&txn, &store.project_id, &store.server_id)?;
    for o in &d.originals {
        let seg = o.segment();
        let h = &seg.header;
        let (Some(last), Some(name)) = (seg.records.last(), view::seg_name(o)) else {
            continue;
        };
        let stored: Option<String> = txn
            .query_row(
                "SELECT tx_hash FROM txs WHERE branch = ?1 AND seq = ?2",
                params![branch, to_i64(h.last_seq)?],
                |r| r.get(0),
            )
            .optional()?;
        if stored.as_deref() != Some(hash_bytes(last).as_str()) {
            continue;
        }
        let ours = own.contains(&h.writer_id);
        let added = txn.execute(
            "INSERT INTO segments (branch, hash, name, epoch, first_seq, last_seq, pack, replaces, state)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, '[]', ?7) ON CONFLICT(hash) DO NOTHING",
            params![
                branch,
                seg.hash,
                name,
                to_i64(h.epoch)?,
                to_i64(h.first_seq)?,
                to_i64(h.last_seq)?,
                if ours { "exported" } else { "imported" },
            ],
        )?;
        if added > 0 && !ours {
            crate::history::note_segment_writer(&txn, &h.writer_id)?;
        }
    }
    let ends: i64 = txn.query_row(
        "SELECT COUNT(*) FROM segments WHERE branch = ?1 AND last_seq = ?2 AND pack = 0
         AND state IN ('exported', 'imported')",
        params![branch, to_i64(d.last_seq)?],
        |r| r.get(0),
    )?;
    txn.commit()?;
    Ok(ends > 0)
}

/// Parks the orphans of `branch` that a run looked at and kept at `now` (past their grace;
/// `fresh`: nothing changed since the run started, `super::park::park`), against the listing
/// the run started with. One still in its grace was not looked at: it stays unparked.
pub(super) fn park_orphans(store: &mut Store, branch: &str, fresh: bool, now: Instant) {
    let grace = state::grace_of(store, None);
    let parks: Vec<(String, Option<Park>)> = store
        .compact
        .orphans
        .iter()
        .filter(|(_, o)| o.branch == branch && now.saturating_duration_since(o.since) >= grace)
        .map(|(h, o)| {
            (
                h.clone(),
                park::park(store, branch, o.watched(), Waits::Anything, fresh, now),
            )
        })
        .collect();
    for (h, p) in parks {
        if let Some(o) = store.compact.orphans.get_mut(&h) {
            o.parked = p;
        }
    }
}

/// Every orphan unparked (`fin project compact`).
pub(super) fn unpark(store: &mut Store) {
    for o in store.compact.orphans.values_mut() {
        o.parked = None;
    }
}

/// Holds off the orphans of `branch` until `at` at least.
pub(super) fn keep_until(store: &mut Store, branch: &str, at: Instant) {
    for o in store.compact.orphans.values_mut() {
        if o.branch == branch {
            o.retry_at = Some(o.retry_at.map_or(at, |t| t.max(at)));
        }
    }
}

/// With the store: unless overtaken, the read checked against the database now, and the
/// due orphan packs of `branch` it shows are duplicates (module docs), with their epochs.
fn check_now(
    store: &mut Store,
    planned: &Planned,
    branch: &str,
    scanned: Scanned,
    listed: &[ManifestName],
    now: Instant,
) -> Result<Result<ToDelete, Step<()>>, StoreError> {
    if !planned.fresh(store) {
        return Ok(Err(Step::Overtaken));
    }
    let v = match scanned.finish(store)? {
        Ok(v) => v,
        Err(why) => return Ok(Err(Step::Wait(why))),
    };
    let seen = &store.compact.seen;
    if listed
        .iter()
        .any(|n| seen.get(n).is_none_or(|s| s.manifest.is_none()))
    {
        return Ok(Err(Step::Wait(
            "a compaction manifest is not read yet".into(),
        )));
    }
    let named: HashSet<&str> = seen
        .values()
        .filter_map(|s| s.manifest.as_ref())
        .filter(|m| m.branch == branch)
        .flat_map(|m| m.packs.iter().map(String::as_str))
        .collect();
    let grace = state::grace_of(store, None);
    let due: Vec<&Orphan> = store
        .compact
        .orphans
        .values()
        .filter(|o| o.branch == branch && now.saturating_duration_since(o.since) >= grace)
        .collect();
    let by_hash: HashMap<&str, &SegRef> = v.segs.iter().map(|s| (s.hash(), s)).collect();
    let mut packs = vec![];
    for o in due {
        let Some(p) = v.by_name.get(&o.name) else {
            continue;
        };
        if !p.header().pack
            || named.contains(o.name.as_str())
            || v.other_record.contains(&o.name)
            || v.off_chain.contains(p.hash())
            || !v.all_exported(p)
            || p.txs().len() != p.segment().records.len()
        {
            continue;
        }
        // Every replaced segment present, settled on the chain, and holding the pack's
        // records byte for byte: the pack adds nothing.
        let mut held: HashMap<&str, &[u8]> = HashMap::new();
        let all = p.header().replaces.iter().all(|r| {
            by_hash.get(r.hash.as_str()).is_some_and(|s| {
                let ok = !s.header().pack
                    && !v.off_chain.contains(s.hash())
                    && v.all_exported(s)
                    && s.txs().len() == s.segment().records.len();
                if ok {
                    for (m, b) in s.txs().iter().zip(s.records()) {
                        held.insert(m.tx_hash.as_str(), b);
                    }
                }
                ok
            })
        });
        let same = p
            .txs()
            .iter()
            .zip(p.records())
            .all(|(m, b)| held.get(m.tx_hash.as_str()) == Some(&b));
        if all && same {
            packs.push(Doomed {
                name: o.name.clone(),
                epoch: o.epoch,
                last_seq: p.header().last_seq,
                originals: p
                    .header()
                    .replaces
                    .iter()
                    .filter_map(|r| by_hash.get(r.hash.as_str()).map(|s| (*s).clone()))
                    .collect(),
            });
        }
    }
    let kind = store.import.kind;
    let ours = crate::import::known_now(&store.conn, branch, true, kind)?;
    Ok(Ok((v, packs, kind, ours)))
}

/// Notes what removing abandoned manifest `name` did (with the store). `true`: the run stops.
pub(super) fn removed(
    store: &mut Store,
    report: &mut super::CompactReport,
    name: &ManifestName,
    step: Step<bool>,
    now: Instant,
) -> Result<bool, StoreError> {
    let label = name.to_string();
    match step {
        Step::Done(finished) => {
            store.compact.seen.remove(name);
            let mut all = state::abandoned(store)?;
            if all.remove(&label).is_some() {
                state::set_abandoned(store, &all)?;
            }
            if finished {
                report.finished.push(label);
            }
        }
        Step::Gone => {
            store.compact.seen.remove(name);
        }
        Step::Wait(why) => {
            if let Some(s) = store.compact.seen.get_mut(name) {
                s.retry_at = Some(now + RETRY);
            }
            report.waiting.push((label, why));
        }
        Step::Abandon(why) => report.abandoned.push((label, why)),
        Step::Stopped(why) => {
            report.skipped = Some(why);
            store.compact.seen.clear();
            store.compact.orphans.clear();
            return Ok(true);
        }
        Step::Overtaken => {
            report.skipped = Some(super::OVERTAKEN.into());
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
#[path = "park_tests.rs"]
mod park_tests;

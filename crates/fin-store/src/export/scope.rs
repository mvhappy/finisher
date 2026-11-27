//! Which branches an export round writes (`super` module docs, step 1): the round's gate
//! ([`begin`]) and, after the temp sweep, each branch's own lease and subtree
//! ([`after_sweep`]).

use std::sync::Arc;
use std::time::Instant;

use super::policy::SWEEP_EVERY;
use super::policy::{Fence, TempSweep};
use super::rows::{last_pending, pending_branches};
use crate::folder::SegmentStore;
use crate::{Store, StoreError};

/// Under the lock: whether this server may export now (in memory), and the temp sweep if due,
/// fenced by the lease of `main` or else the first branch held and not blocked: the round's
/// one fresh fence pass (spec 4 §4.9.3 "Fencing rides on the shared beat").
pub(super) fn begin(
    store: &mut Store,
    now: Instant,
) -> Option<(Fence, Option<TempSweep>, Arc<dyn SegmentStore>)> {
    // Read-only for the project (or `main`'s subtree, the whole project), or holding no lease
    // that is caught up: nothing is exported. Each branch's own lease, block and subtree are
    // looked at per branch ([`after_sweep`]).
    if store.project_read_only().is_some() || store.import.scopes.contains_key(crate::MAIN) {
        return None;
    }
    let mut held = store.export.leases.held();
    held.retain(|b| !store.ctl.gated(b));
    let sweep_by = held
        .iter()
        .find(|b| *b == crate::MAIN)
        .or(held.first())?
        .clone();
    let due = store
        .export
        .last_sweep
        .is_none_or(|t| now.saturating_duration_since(t) >= SWEEP_EVERY);
    let sweep = due.then(|| std::mem::take(&mut store.export.temps));
    Some((
        store.export.leases.fence(&sweep_by),
        sweep,
        store.folder.clone(),
    ))
}

/// Under the lock, after the sweep: the branches to export now, each with its last pending
/// seq (records committed during the pass wait for the next one, and its delay); `None` when
/// nothing is pending or the delay has not passed.
pub(super) fn after_sweep(
    store: &mut Store,
    now: Instant,
    force: bool,
    swept: Option<TempSweep>,
) -> Result<Option<Vec<(String, u64)>>, StoreError> {
    if let Some(t) = swept {
        store.export.temps = t;
        store.export.last_sweep = Some(now);
    }
    let branches = pending_branches(&store.conn)?;
    if branches.is_empty() {
        store.export.pending_since = None;
        store.export.error = None;
        // Nothing unexported: every lease may go idle.
        store.note_exported_branches();
        return Ok(None);
    }
    let since = *store.export.pending_since.get_or_insert(now);
    if !force
        && now.saturating_duration_since(since)
            < store.export.policy.delay(now, store.storage_kind())
    {
        return Ok(None);
    }
    let mut out = Vec::with_capacity(branches.len());
    for b in branches {
        // A branch read-only by its subtree stops; the rest export (`crate::scope`). A
        // `REMOTE_OWNER` branch exports too: its rows were committed while this folder could
        // append, and fail-closed refuses new writes, never the export of committed ones
        // (spec 4 §4.9.4 "Branch authority").
        if store.import.scopes.contains_key(&b) {
            continue;
        }
        // A branch is exported only under its own lease (spec 4 §4.9.5 "Segments": a segment's
        // epoch is its branch's): one not held (lost in the round's fence pass, too) waits for
        // its next acquisition, and one the ordering rule blocks until it has caught up (spec
        // 4 §4.9.3); the others export.
        if !store.holds(&b) || store.ctl.gated(&b) {
            continue;
        }
        if let Some(last) = last_pending(&store.conn, &b)? {
            out.push((b, last));
        }
    }
    Ok(Some(out))
}

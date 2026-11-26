//! [`close`]: the export pass a store's close runs, then its leases' release.

use std::time::Instant;

use super::{ExportReport, export_pending, unexported_branches};
use crate::{Store, StoreError};

/// [`Store::close`]: a forced export pass, then each branch's lease is released
/// ([`crate::lease::authority::HeldLease::release`]) if this pass left nothing of that branch
/// unexported. A branch with records still unexported (a folder failure, read-only, not caught
/// up) keeps its lease unreleased: they stay this server's to export on its next open (the
/// restart shortcut), and others wait out staleness as before.
pub(crate) fn close(store: &mut Store, now: Instant) -> Result<ExportReport, StoreError> {
    // A twin exports nothing and releases nothing (spec 4 §4.9.1, `crate::devices::twin`).
    if store.shared_refusal().is_some() {
        store.drop_shared();
        return Ok(ExportReport::default());
    }
    let report = export_pending(store, now, true)?;
    let pending = unexported_branches(&store.conn);
    // A test lease is taken and dropped too (it has nothing to mark).
    for (branch, lease) in store.export.leases.take_all() {
        let flushed =
            report.error.is_none() && pending.as_ref().is_some_and(|p| !p.contains(&branch));
        if flushed {
            lease.release();
        }
    }
    Ok(report)
}

//! [`close`]: the export pass a store's close runs, then its lease's release.

use std::time::Instant;

use super::{ExportReport, export_pending, pending_branches};
use crate::{Store, StoreError};

/// [`Store::close`]: a forced export pass, then the lease is released
/// ([`crate::lease::authority::HeldLease::release`]: `main`'s branch lease) if this pass left
/// nothing unexported. With records
/// still unexported (a folder failure, read-only, not caught up) it is not: they stay this
/// server's to export on its next open (the restart shortcut), and others wait out staleness
/// as before.
pub(crate) fn close(store: &mut Store, now: Instant) -> Result<ExportReport, StoreError> {
    // A twin exports nothing and releases nothing (spec 4 §4.9.1, `crate::devices::twin`).
    if store.shared_refusal().is_some() {
        store.drop_shared();
        return Ok(ExportReport::default());
    }
    let report = export_pending(store, now, true)?;
    let flushed =
        report.error.is_none() && pending_branches(&store.conn).is_ok_and(|b| b.is_empty());
    // A test lease is taken and dropped too (it has nothing to mark).
    if flushed && let Some(lease) = std::mem::take(&mut store.export.lease).0 {
        lease.release();
    }
    Ok(report)
}

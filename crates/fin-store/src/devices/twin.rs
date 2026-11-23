//! A store that finds its server id shared with a live twin (spec 4 §4.9.1 "Twins detected
//! at run time"): it drops its lease at once, so the other twin can take the project over
//! without waiting for this one's next open, takes no lease again (no poll, no takeover),
//! and refuses every write with `SERVER_ID_SHARED` until the next open renews the id. Every
//! project open under the same server id does the same at its next write or poll
//! (`server-id.shared`).
//!
//! The lease is dropped, not released: its heartbeat stops and others take it once it is
//! stale, as after a crash, so an export already past its fence (outside the store lock)
//! cannot land after another server took the lease (#429 review). Records not exported yet
//! stay in this database; the renewed id is a new writer, so they come back as any
//! unexported tail does (spec §3.4).

use crate::export::StoreLease;
use crate::lease::LeaseState;
use crate::tick::Gate;
use crate::{Store, StoreError};

impl Store {
    /// Claims (or re-checks) this device's namespace in the folder ([`super::ensure`]). A
    /// twin found drops the lease ([`Store::drop_shared`]).
    pub(crate) fn ensure_namespace(&mut self) -> Result<super::Namespace, StoreError> {
        match super::ensure(&self.conn, &self.device()) {
            Ok(ns) => {
                self.namespace = Some(ns.clone());
                Ok(ns)
            }
            Err(e) => {
                if super::shared_here(&self.conn, &self.device()) {
                    self.drop_shared();
                }
                Err(e)
            }
        }
    }

    /// `SERVER_ID_SHARED` while this server's id is the shared one ([`super::shared_here`]).
    pub(crate) fn shared_refusal(&self) -> Option<StoreError> {
        super::shared_refusal(&self.conn, &self.device())
    }

    /// Drops the lease of a twin (module docs).
    pub(crate) fn drop_shared(&mut self) {
        if matches!(self.export.lease, StoreLease::Lease(_)) {
            // Dropping the lease stops and joins its heartbeat thread; nothing is released.
            self.export.lease = StoreLease::NotHeld;
            self.ctl.check_error = None;
            self.ctl.gate = Gate::Open;
            self.phase.io_gen += 1;
        }
        self.ctl.seen = LeaseState::Lost {
            reason: "another live server uses this server's id: the lease was let go until the next open renews the id"
                .to_string(),
        };
    }
}

//! A store that finds its server id shared with a live twin (spec 4 §4.9.1 "Twins detected
//! at run time"): it releases its lease at once, so the other twin takes the project over
//! without waiting for this one's next open, takes no lease again (no poll, no takeover),
//! and refuses every write with `SERVER_ID_SHARED` until the next open renews the id.

use crate::export::StoreLease;
use crate::lease::LeaseState;
use crate::tick::Gate;
use crate::{Store, StoreError};

impl Store {
    /// Claims (or re-checks) this device's namespace in the folder ([`super::ensure`]). A
    /// twin found releases the lease ([`Store::release_shared`]).
    pub(crate) fn ensure_namespace(&mut self) -> Result<super::Namespace, StoreError> {
        match super::ensure(&self.conn, &self.device()) {
            Ok(ns) => {
                self.namespace = Some(ns.clone());
                Ok(ns)
            }
            Err(e) => {
                if super::shared_here(&self.conn, &self.device()) {
                    self.release_shared();
                }
                Err(e)
            }
        }
    }

    /// `SERVER_ID_SHARED` while this server's id is the shared one ([`super::shared_here`]).
    pub(crate) fn shared_refusal(&self) -> Option<StoreError> {
        super::shared_refusal(&self.conn, &self.device())
    }

    /// Releases the lease of a twin (module docs). Folder I/O: never under a database
    /// transaction.
    fn release_shared(&mut self) {
        if let StoreLease::Lease(lease) = std::mem::take(&mut self.export.lease) {
            lease.release();
            self.ctl.check_error = None;
            self.ctl.gate = Gate::Open;
            self.phase.io_gen += 1;
        }
        self.ctl.seen = LeaseState::Lost {
            reason: "another live server uses this server's id: the lease was released until the next open renews the id"
                .to_string(),
        };
    }
}

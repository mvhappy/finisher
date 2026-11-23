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

use std::path::PathBuf;

use crate::export::StoreLease;
use crate::lease::LeaseState;
use crate::tick::Gate;
use crate::{Store, StoreError};

/// This server's id and server data, taken with the store, so folder I/O outside the store
/// lock can see a twin marked meanwhile by another project of the id (#523): the fences of
/// export and compaction check it right before each folder write or delete, as they check
/// the lease. What a marker written after that check lets through is the same window as a
/// lease lost after it.
#[derive(Debug, Clone)]
pub(crate) struct TwinMark {
    server_data: PathBuf,
    server_id: String,
}

impl TwinMark {
    /// Whether the id is marked shared (`server-id.shared`; one small file read).
    pub(crate) fn marked(&self) -> bool {
        crate::server_id::marked_shared(&self.server_data, &self.server_id)
    }
}

impl Store {
    /// This store's [`TwinMark`].
    pub(crate) fn twin_mark(&self) -> TwinMark {
        TwinMark {
            server_data: self.device().server_data.to_path_buf(),
            server_id: self.server_id.clone(),
        }
    }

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

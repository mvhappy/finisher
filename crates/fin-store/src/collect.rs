//! The project's collection flag (plan D, Decision 13): `finisher.project.json` `collect`.
//! `"never"` binds every collaborator's server (the journal records nothing for the project
//! and purges what it has); absent follows each user's settings, and `"default"` is written
//! as absent. The flag lives in the project file, not the op log: it is project-wide, an
//! undo or a merge cannot change it, and it needs no new op. The file already syncs with the
//! folder and is re-read by followers, and older Finishers keep the key on rewrite
//! (`ProjectFile.other`).
//!
//! The store caches the value read at open and from each re-read; a change queues
//! [`StoreEvent::Collect`] for the next tick (fin-node feeds it to the journal). A file that
//! cannot be read changes nothing.

use serde_json::Value;

pub use fin_core::events::CollectPolicy;

use crate::project_file::{self, ProjectFile};
use crate::{Store, StoreError, StoreEvent};

/// The policy a project file states. A value this build does not know reads as `never`:
/// a newer Finisher's stricter flag is honoured, not dropped.
pub fn policy_of(f: &ProjectFile) -> CollectPolicy {
    match &f.collect {
        None => CollectPolicy::Default,
        Some(Value::String(s)) if s == "default" => CollectPolicy::Default,
        Some(_) => CollectPolicy::Never,
    }
}

impl Store {
    /// The project's collection policy as last read (at open, then by every re-read).
    pub fn collect_policy(&self) -> CollectPolicy {
        self.collect
    }

    /// What a read of the project file says: a newer format makes the project read-only
    /// (`NEWER_FORMAT`), and a changed `collect` queues [`StoreEvent::Collect`].
    pub fn observe_project_file(&mut self, f: &ProjectFile) {
        self.file_newer = f.is_newer();
        self.file_old = f.is_old();
        self.home = f.replica_of.is_none();
        let p = policy_of(f);
        if p != self.collect {
            self.collect = p;
            self.follow.queued.push(StoreEvent::Collect(p));
        }
    }

    /// Writes the flag into the project file (`never` as `"never"`, `default` as no key),
    /// updates the cache and queues the event when it changed. Needs the writer lease, as
    /// any folder write: the cached state, then a full lease check before the rewrite and
    /// the in-memory one before the rename (`PROJECT_READ_ONLY`, reason `LEASE_LOST`, when
    /// the lease went since the last tick).
    pub fn set_collect(&mut self, policy: CollectPolicy) -> Result<(), StoreError> {
        // A twin writes nothing to the folder (spec 4 §4.9.1).
        if let Some(e) = self.shared_refusal() {
            return Err(e);
        }
        if let Some(reason) = self.read_only() {
            return Err(crate::import::read_only_error(&self.project_id, reason));
        }
        // `main`'s lease reason (`LEASE_HELD {branch, holder}`, `LEASE_LOST`, `CATCHING_UP`).
        if let Some(e) = self.lease_refusal_of(crate::MAIN) {
            return Err(e.into());
        }
        let lost =
            |s: &Store, e: &fin_core::CoreError| crate::import::lease_lost_error(&s.project_id, e);
        // A write of the project file: under `main`'s lease, acquired for it (spec 4 §4.9.3).
        let main = [crate::MAIN.to_string()];
        if let Some((_, Err(state))) = self.acquire_lifting(&main, false)?.pop() {
            let e = crate::write::lease_refusal(&self.project_id, crate::MAIN, &state);
            return Err(e.into());
        }
        // A folder write takes a full check (the cached state may be a tick old).
        let epoch = self
            .export
            .leases
            .check(crate::MAIN)
            .map_err(|e| lost(self, &e))?;
        let folder = self.folder.clone();
        let mut f = project_file::read_in(folder.as_ref())?;
        f.collect = match policy {
            CollectPolicy::Never => Some(Value::String("never".into())),
            CollectPolicy::Default => None,
        };
        let key = crate::folder::FolderKey::project_file();
        let bytes = project_file::encode(&f)?;
        let mut before_publish = || match self.export.leases.quick_check(crate::MAIN) {
            Ok(e) if e == epoch => Ok(()),
            Ok(e) => {
                let cause = fin_core::CoreError::new(
                    "LEASE_LOST",
                    format!("the lease changed from epoch {epoch} to {e} during the write"),
                );
                Err(lost(self, &cause).into())
            }
            Err(e) => Err(lost(self, &e).into()),
        };
        let written = folder.publish_replacing(&key, &bytes, &mut before_publish);
        // A tick's project-file read from before this write is stale (`crate::tick`).
        self.phase.io_gen += 1;
        match written {
            Ok(()) => {}
            Err(crate::folder::PublishError::Io(e)) => return Err(folder.unwritable(&key)(e)),
            Err(crate::folder::PublishError::Refused(e)) => return Err(e.into()),
        }
        self.observe_project_file(&f);
        Ok(())
    }
}

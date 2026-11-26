//! A project that needs a newer Finisher (`NEWER_FORMAT`) is followed, never led: this server
//! does not take, renew or take over the lease while the project file
//! ([`crate::ProjectFile::is_newer`]) or the last import pass (a newer segment or record)
//! says so. A lease held when that turns true is let go at once. A project file in an older
//! layout (`OLD_LAYOUT`, [`crate::ProjectFile::is_old`], spec §4.9.5) is followed the same
//! way: it is read, never converted or written. Otherwise a machine running
//! the older Finisher would hold the lease it cannot write under and lock out the machine that
//! can (it would wait out the staleness, or need a confirmed takeover on a sync folder).
//!
//! Letting go drops the store's lease ([`crate::lease::branch::BranchLease`]): its fence
//! refuses from then on, and its table releases the record once no fence of it remains, unless
//! the database holds rows not yet exported (then it is left to go stale; U2 stage 3 Task 5a).
//! While newer, nothing of the lease touches `.finisher/`: no
//! claim, no `lease.json` write and no clock probe (`lease.probe-*`), since the probe exists
//! only to judge staleness for an acquisition, and reading the folder needs none.

use fin_core::CoreError;
use serde_json::json;

use crate::ReadOnlyReason;
use crate::export::StoreLease;
use crate::lease::LeaseState;
use crate::tick::Gate;
use crate::{Store, StoreError};

const WHY: &str = "the project needs a newer Finisher: this server follows it without the lease";
const WHY_OLD: &str =
    "the project folder is in an older layout: this server follows it without the lease";

impl Store {
    /// Whether the project file or the last import pass says the project needs a newer
    /// Finisher.
    pub(crate) fn newer_format(&self) -> bool {
        self.file_newer || self.import.newer()
    }

    /// Why this server follows the project without the lease, if it does: `NewerFormat`
    /// (which wins) or `OldLayout`.
    fn follow_only(&self) -> Option<ReadOnlyReason> {
        if self.newer_format() {
            Some(ReadOnlyReason::NewerFormat)
        } else if self.file_old {
            Some(ReadOnlyReason::OldLayout)
        } else {
            None
        }
    }

    /// While [`Store::newer_format`] or the project file is old: lets go of a held lease
    /// (module docs) and reports why there is none. Returns whether it is either.
    pub(crate) fn follow_if_newer(&mut self) -> bool {
        let Some(why) = self.follow_only() else {
            return false;
        };
        if self.export.lease.real().is_some() {
            // Dropping the lease stops and joins its heartbeat thread.
            self.export.lease = StoreLease::default();
            self.phase.io_gen += 1;
            self.ctl.gate = Gate::Open;
            self.ctl.check_error = None;
        }
        if self.export.lease.0.is_none() {
            let reason = if why == ReadOnlyReason::OldLayout {
                WHY_OLD
            } else {
                WHY
            };
            self.ctl.seen = LeaseState::lost(crate::lease::LostKind::Unavailable, reason);
        }
        true
    }

    /// Why the folder at our path, holding `.finisher/` (checked first), is not ours to lease
    /// (#401): its project file names another project (ours moved away and another was
    /// created here), or it has none (a copy under way, whose `.finisher/` came first). A
    /// create writes its project file before `.finisher/`, so our own folder always has it.
    /// `retry` (a takeover) reads as an open does, so a file that briefly looks missing on
    /// network storage (replaced over NFS or SMB) is not taken for none; a poll reads once,
    /// never stalling its tick, and a refusal there is looked at again by the next poll.
    /// `None`: ours, or the file cannot be read now.
    pub(crate) fn not_ours_here(&self, retry: bool) -> Option<String> {
        let at = self.project_dir.display();
        let folder = self.folder.as_ref();
        let read = if retry {
            crate::project_file::read_in(folder)
        } else {
            crate::project_file::read_once_in(folder)
        };
        match read {
            Ok(f) if f.id != self.project_id => Some(format!("{at} holds project {} now", f.id)),
            Err(e) if e.code() == "PROJECT_NOT_FOUND" => {
                Some(format!("{at} has .finisher/ but no project file"))
            }
            _ => None,
        }
    }

    /// `LEASE_TAKEOVER_REFUSED` (`NEWER_FORMAT` or `OLD_LAYOUT`) for a takeover of a project
    /// this server only follows.
    pub(crate) fn newer_takeover_refused(&self) -> StoreError {
        let why = self.follow_only().unwrap_or(ReadOnlyReason::NewerFormat);
        let message = match why {
            ReadOnlyReason::OldLayout => {
                "lease takeover refused: the project folder is in an older layout"
            }
            _ => "lease takeover refused: the project needs a newer Finisher",
        };
        CoreError::new("LEASE_TAKEOVER_REFUSED", message)
            .with_details(json!({ "reason": why, "projectId": self.project_id }))
            .with_fix(why.fix())
            .into()
    }
}

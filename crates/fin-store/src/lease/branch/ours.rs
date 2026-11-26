//! What a branch lease knows of its own record in the folder ([`Ours`]): the looks its release
//! makes and the release itself, which outlive the lease when it is dropped without one (the
//! beat thread writes that release once nothing of the lease can still write: [`super::held`]).
//! The lease's fence is its table's shared pass (`super::super::scheduler`), not these looks.

use std::path::PathBuf;

use super::super::Params;
use super::super::claim;
use super::super::clock::ServerClock;
use super::super::names::{self, Claims};
use super::super::record::{self, BranchRecord, Seen};
use crate::fsio;

/// One lease's record, as this server wrote it, and how to look at the branch's files.
pub(super) struct Ours {
    /// `.finisher/leases/`.
    pub dir: PathBuf,
    pub branch: String,
    pub mine: BranchRecord,
    pub params: Params,
    pub clock: ServerClock,
}

/// Why a look refused (as `super::super::super::fence::Fence`).
pub(super) enum Look {
    /// The record is not this lease's any more (or a young claim above it exists).
    Lost,
    /// The look could not tell.
    Unsure,
}

impl Ours {
    pub fn path(&self) -> PathBuf {
        self.dir.join(names::branch_record(&self.branch))
    }

    /// The record still names this lease: our device hash, run and epoch, not released.
    pub fn verify(&self) -> Result<(), Look> {
        match record::read_branch_settled(&self.path()) {
            Ok(Seen::Valid(r)) if r == self.mine => Ok(()),
            Ok(Seen::Missing | Seen::Valid(_)) => Err(Look::Lost),
            Err(_) | Ok(Seen::Placeholder | Seen::Corrupt(_)) => Err(Look::Unsure),
        }
    }

    /// No claim of the branch above our epoch younger than stale-after (an unknown age counts
    /// as young), as the project lease's (`super::super::super::fence`).
    pub fn no_newer_claim(&self) -> Result<(), Look> {
        let claims = Claims::Branch(&self.branch);
        let found = claim::list_in(&self.dir, claims).map_err(|_| Look::Unsure)?;
        let server_now = self.clock.now_server_ms(self.params.clock.now());
        let stale_ms = i64::try_from(self.params.stale_after.as_millis()).unwrap_or(i64::MAX);
        let young = |c: &claim::ClaimFile| match (server_now, c.server_ms) {
            (Some(now), Some(m)) => now - m <= stale_ms,
            _ => true,
        };
        if found.iter().any(|c| c.epoch > self.mine.epoch && young(c)) {
            return Err(Look::Lost);
        }
        Ok(())
    }

    /// Marks the record released (after the caller's looks passed): whether it reads back so.
    /// A failed write puts our record back (best effort).
    pub fn mark_released(&self) -> bool {
        if crate::reserved::no_links(&self.dir).is_err() {
            return false;
        }
        let path = self.path();
        let mut released = self.mine.clone();
        released.released = true;
        if fsio::write_in_place(&path, &record::encode_branch(&released)).is_err() {
            let _ = fsio::write_in_place(&path, &record::encode_branch(&self.mine));
            return false;
        }
        matches!(record::read_branch_settled(&path), Ok(Seen::Valid(r)) if r == released)
    }
}

//! What a branch lease knows of its own record in the folder ([`Ours`]): the looks its release
//! makes and the release itself, which outlive the lease when it is dropped without one (the
//! beat thread writes that release once nothing of the lease can still write: [`super::held`]).
//! The lease's fence is its table's shared pass (`super::super::scheduler`), not these looks.
//!
//! The release writes in place, so a write cut short (an SMB disconnect) whose put-back failed
//! too leaves our record torn: every byte that of our record or of it released. That record,
//! and only that (§3.5's exception for our own torn record, #55), is mended by writing it
//! released, when no claim above our epoch exists (of any age) and the path still reaches the
//! folder (`Ours::mend_released`). A held lease's own record torn so is written back held, by
//! its table's fence pass ([`Ours::mend_held`]). Either mend looks for claims again after its
//! write, as the landed repairs do (§3.5 step 5): an acquirer that claimed above us and wrote
//! its record between our look and our write lost that record to ours, and the branch is not
//! ours to trust.

use std::path::PathBuf;

use super::super::Params;
use super::super::claim;
use super::super::clock::ServerClock;
use super::super::names::{self, Claims};
use super::super::record::{self, BranchRecord, Seen};
use super::super::scheduler::Released;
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
    /// The record is this lease's, released already.
    Released,
    /// The record does not decode, even re-read: its bytes, perhaps our own write torn.
    Torn(Vec<u8>),
    /// The look could not tell.
    Unsure,
}

impl Ours {
    /// The same lease's looks in `leases/` `dir` (its folder found elsewhere, #629).
    pub fn at(&self, dir: &std::path::Path) -> Ours {
        Ours {
            dir: dir.to_path_buf(),
            branch: self.branch.clone(),
            mine: self.mine.clone(),
            params: self.params.clone(),
            clock: self.clock.clone(),
        }
    }

    pub fn path(&self) -> PathBuf {
        self.dir.join(names::branch_record(&self.branch))
    }

    /// The record still names this lease: our device hash, run and epoch, not released.
    pub fn verify(&self) -> Result<(), Look> {
        match record::read_branch_settled(&self.path()) {
            Ok(Seen::Valid(r)) if r == self.mine => Ok(()),
            Ok(Seen::Valid(r)) if r == self.released() => Err(Look::Released),
            Ok(Seen::Missing | Seen::Valid(_)) => Err(Look::Lost),
            Ok(Seen::Corrupt(bytes)) => Err(Look::Torn(bytes)),
            Err(_) | Ok(Seen::Placeholder) => Err(Look::Unsure),
        }
    }

    fn released(&self) -> BranchRecord {
        BranchRecord {
            released: true,
            ..self.mine.clone()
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
        self.write_record(&self.released(), true)
    }

    /// The release with its looks (§3.5 "Release on a clean close"): the record still ours and
    /// no young claim above our epoch, then the write, then the claims again. `Written` once it
    /// reads released (now or before; our own torn release mended, [`Ours::mend_released`]);
    /// `NotOurs` when the record is another's, or a young claim above ours shows right after our
    /// write (a takeover's record, written between our looks and our write, lost to ours); `Retry`
    /// when a look cannot tell or the write fails (our record put back, best effort).
    /// `before_write` runs right before the write.
    pub fn release(&self, before_write: &mut dyn FnMut()) -> Released {
        match self.verify().and_then(|()| self.no_newer_claim()) {
            Ok(()) => {
                before_write();
                if !self.mark_released() {
                    return Released::Retry;
                }
                match self.no_newer_claim() {
                    Err(Look::Lost) => Released::NotOurs,
                    Ok(()) | Err(_) => Released::Written,
                }
            }
            Err(Look::Released) => Released::Written,
            Err(Look::Torn(seen)) => self.mend_released(&seen, before_write),
            Err(Look::Lost) => Released::NotOurs,
            Err(Look::Unsure) => Released::Retry,
        }
    }

    /// Writes the release over `seen` (the record read, not decoding) when that is provably our
    /// own release, or its put-back, landed in part, and no claim above our epoch exists, of any
    /// age (module docs). `Written` when it reads back so and the claims, listed again, still
    /// show none above us; `NotOurs` when they do (an acquirer's record, written meanwhile, lost
    /// to ours: never counted released, nor found "ours, released" by a later try); `Retry`
    /// when it is not provably ours, a claim is above us already, or the write fails.
    fn mend_released(&self, seen: &[u8], before_write: &mut dyn FnMut()) -> Released {
        let mine = record::encode_branch(&self.mine);
        let released = record::encode_branch(&self.released());
        if !record::provably_ours(seen, &mine, &released) || !self.no_claim_above() {
            return Released::Retry;
        }
        before_write();
        if !self.write_record(&self.released(), false) {
            return Released::Retry;
        }
        match self.claim_above() {
            Some(true) => Released::NotOurs,
            // A listing that fails after the write: the record reads released, nothing says
            // otherwise (as the plain release's re-check).
            Some(false) | None => Released::Written,
        }
    }

    /// Writes our record back over `seen` (the record read, not decoding) when every byte of it
    /// is that of our record or of it released (a write of ours landed in part, either way),
    /// no claim above our epoch exists (of any age) and the path still reaches the folder: the
    /// lease is held, so it is its held record that goes back (module docs). Whether it reads
    /// back so with still no claim above our epoch, of any age (the pass's verdict on the
    /// branch). `before_write` runs right before the write (a test hook's point).
    pub fn mend_held(&self, seen: &[u8], before_write: &mut dyn FnMut()) -> bool {
        let mine = record::encode_branch(&self.mine);
        let released = record::encode_branch(&self.released());
        let ours = record::provably_ours(seen, &mine, &released)
            || record::provably_ours(seen, &released, &mine);
        ours && self.no_claim_above()
            && {
                before_write();
                self.write_record(&self.mine, false)
            }
            && self.no_claim_above()
    }

    /// No claim of the branch above our epoch, of any age (every acquirer claims above every
    /// epoch first); a listing that fails says no.
    fn no_claim_above(&self) -> bool {
        self.claim_above() == Some(false)
    }

    /// Whether a claim of the branch above our epoch exists, of any age (`None`: the listing
    /// failed).
    fn claim_above(&self) -> Option<bool> {
        claim::list_in(&self.dir, Claims::Branch(&self.branch))
            .ok()
            .map(|c| c.iter().any(|c| c.epoch > self.mine.epoch))
    }

    /// `r` written in place (our record put back after a failed write, if `put_back`), unless
    /// the path no longer reaches the folder: whether it reads back as `r`.
    fn write_record(&self, r: &BranchRecord, put_back: bool) -> bool {
        if crate::reserved::no_links(&self.dir).is_err() {
            return false;
        }
        let path = self.path();
        #[cfg(any(test, feature = "test-hooks"))]
        let failed = super::super::hooks::branch_write_fails(&self.dir, &self.branch);
        #[cfg(not(any(test, feature = "test-hooks")))]
        let failed = false;
        if failed || fsio::write_in_place(&path, &record::encode_branch(r)).is_err() {
            if put_back {
                let _ = fsio::write_in_place(&path, &record::encode_branch(&self.mine));
            }
            return false;
        }
        matches!(record::read_branch_settled(&path), Ok(Seen::Valid(v)) if v == *r)
    }
}

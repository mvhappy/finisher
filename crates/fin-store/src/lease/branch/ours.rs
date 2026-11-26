//! What a branch lease knows of its own record in the folder ([`Ours`]): the looks its release
//! makes and the release itself, which outlive the lease when it is dropped without one (the
//! beat thread writes that release once nothing of the lease can still write: [`super::held`]).
//! The lease's fence is its table's shared pass (`super::super::scheduler`), not these looks.
//!
//! **The folder released is the folder acquired (#629, spec §3.5).** Every release (the
//! holder's, a let-go's, an idle one) and every mend runs at a [`Site`]: the `.finisher` folder
//! the lease was acquired in, found by [`Ours::site`] at its start (`super::super::folder`: at
//! its path while that still reaches it, else where its handle says it went, on Linux and
//! macOS). The record is read and written through that folder's handle on Unix (`openat` of
//! `leases/`, then of the record, never through a link, never creating it), so a folder put at
//! the path, even a copy naming our server id and epoch, is never released, and another
//! project's folder swapped in after the looks is never written. The claims are listed through
//! that handle too (`Acquired::list_claims`), before the write and after it, so a swap cannot
//! put another folder's claims in either look. The folder is also found again right before the
//! write and before the claims are listed after it ([`Site::still`]): moved meanwhile, nothing
//! is written (or, after the write, the claims are not looked at). Where there is no handle
//! (Windows) the claims are listed at the path, which [`Site::still`] confirms right before the
//! write and right before that second listing; there the site is the path only while it
//! reaches the folder acquired. Without any identity (a file system without one) the path is
//! used, as before.
//!
//! The release writes in place, so a write cut short (an SMB disconnect) whose put-back failed
//! too leaves our record torn: every byte that of our record or of it released. That record,
//! and only that (§3.5's exception for our own torn record, #55), is mended by writing it
//! released, when no claim above our epoch exists (of any age) and the folder is still where it
//! was found (`Site::mend_released`). A held lease's own record torn so is written back held, by
//! its table's fence pass, only while the path reaches the folder acquired (the pass read the
//! path: [`Ours::site_here`], [`Site::mend_held`]). Either mend looks for claims again after its
//! write, as the landed repairs do (§3.5 step 5): an acquirer that claimed above us and wrote
//! its record between our look and our write lost that record to ours, and the branch is not
//! ours to trust.

use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use super::super::Params;
use super::super::claim;
use super::super::clock::ServerClock;
use super::super::folder::Acquired;
use super::super::names::{self, Claims};
use super::super::record::{self, BranchRecord, Seen};
use super::super::scheduler::Released;
use crate::fsio;

/// One lease's record, as this server wrote it, and where it was acquired.
pub(super) struct Ours {
    /// `.finisher/` as acquired: its path.
    pub dot: PathBuf,
    /// That folder itself (`None`: it had no identity; the path is used).
    pub acquired: Option<Arc<Acquired>>,
    pub branch: String,
    pub mine: BranchRecord,
    pub params: Params,
    pub clock: ServerClock,
}

/// Why a look refused.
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

/// Where one release or mend runs: the folder acquired, as found at its start (module docs).
pub(super) struct Site<'a> {
    ours: &'a Ours,
    /// The folder acquired's `.finisher` path now.
    dot: PathBuf,
}

impl Ours {
    /// The folder acquired, wherever it is now (module docs); `None` when it cannot be found:
    /// nothing is released there (held until stale, as after a crash).
    pub fn site(&self) -> Option<Site<'_>> {
        let dot = match &self.acquired {
            Some(a) => a.locate(&self.dot).ok()?,
            None => self.dot.clone(),
        };
        Some(Site { ours: self, dot })
    }

    /// [`Ours::site`] only while the path still reaches the folder acquired (a fence pass's
    /// mend: what it read came from the path).
    pub fn site_here(&self) -> Option<Site<'_>> {
        self.site().filter(|s| !s.moved())
    }

    fn released(&self) -> BranchRecord {
        BranchRecord {
            released: true,
            ..self.mine.clone()
        }
    }
}

impl Site<'_> {
    /// The folder acquired is no longer at its path (found elsewhere).
    pub fn moved(&self) -> bool {
        self.dot != self.ours.dot
    }

    fn leases(&self) -> PathBuf {
        self.dot.join(names::LEASES_DIR)
    }

    fn name(&self) -> String {
        names::branch_record(&self.ours.branch)
    }

    /// Found again now, the folder acquired is still where this site found it.
    fn still(&self) -> bool {
        match &self.ours.acquired {
            Some(a) => a.locate(&self.ours.dot).is_ok_and(|d| d == self.dot),
            None => true,
        }
    }

    /// `claims` in the site's `leases/`, listed through the folder's handle (module docs).
    fn claims(&self, claims: Claims) -> io::Result<Vec<claim::ClaimFile>> {
        match &self.ours.acquired {
            Some(a) => a.list_claims(&self.leases(), claims),
            None => claim::list_in(&self.leases(), claims),
        }
    }

    /// The record, uncached and re-read while torn, through the folder's handle.
    fn read(&self) -> io::Result<Seen<BranchRecord>> {
        let path = self.leases().join(self.name());
        match &self.ours.acquired {
            Some(a) => {
                let name = self.name();
                record::read_branch_settled_with(&path, &|| a.read_lease_file(&name, &path))
            }
            None => record::read_branch_settled(&path),
        }
    }

    /// `bytes` written in place over the record, through the folder's handle, never creating it.
    fn put(&self, bytes: &[u8]) -> io::Result<()> {
        let path = self.leases().join(self.name());
        match &self.ours.acquired {
            Some(a) => a.write_lease_file(&self.name(), &path, bytes),
            None => fsio::write_in_place(&path, bytes),
        }
    }

    /// The record still names this lease: our device hash, run and epoch, not released.
    pub fn verify(&self) -> Result<(), Look> {
        let mine = &self.ours.mine;
        match self.read() {
            Ok(Seen::Valid(r)) if r == *mine => Ok(()),
            Ok(Seen::Valid(r)) if r == self.ours.released() => Err(Look::Released),
            Ok(Seen::Missing | Seen::Valid(_)) => Err(Look::Lost),
            Ok(Seen::Corrupt(bytes)) => Err(Look::Torn(bytes)),
            Err(_) | Ok(Seen::Placeholder) => Err(Look::Unsure),
        }
    }

    /// No claim of the branch above our epoch younger than stale-after (an unknown age counts
    /// as young).
    pub fn no_newer_claim(&self) -> Result<(), Look> {
        let o = self.ours;
        let claims = Claims::Branch(&o.branch);
        let found = self.claims(claims).map_err(|_| Look::Unsure)?;
        let server_now = o.clock.now_server_ms(o.params.clock.now());
        let stale_ms = i64::try_from(o.params.stale_after.as_millis()).unwrap_or(i64::MAX);
        let young = |c: &claim::ClaimFile| match (server_now, c.server_ms) {
            (Some(now), Some(m)) => now - m <= stale_ms,
            _ => true,
        };
        if found.iter().any(|c| c.epoch > o.mine.epoch && young(c)) {
            return Err(Look::Lost);
        }
        Ok(())
    }

    /// The release with its looks (§3.5 "Release on a clean close"): the record still ours and
    /// no young claim above our epoch, then the write, then the claims again. `Written` once it
    /// reads released (now or before; our own torn release mended, `Site::mend_released`);
    /// `NotOurs` when the record is another's, or a young claim above ours shows right after our
    /// write (a takeover's record, written between our looks and our write, lost to ours); `Retry`
    /// when a look cannot tell, the folder moved since it was found, or the write fails (our
    /// record put back, best effort). `before_write` runs right before the write.
    pub fn release(&self, before_write: &mut dyn FnMut()) -> Released {
        match self.verify().and_then(|()| self.no_newer_claim()) {
            Ok(()) => {
                before_write();
                if !self.write_record(&self.ours.released(), true) {
                    return Released::Retry;
                }
                // Moved since the write: its claims are not to be read in another folder;
                // the record reads released, nothing says otherwise (as a failed listing).
                if !self.still() {
                    return Released::Written;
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
        let mine = record::encode_branch(&self.ours.mine);
        let released = record::encode_branch(&self.ours.released());
        if !record::provably_ours(seen, &mine, &released) || !self.no_claim_above() {
            return Released::Retry;
        }
        before_write();
        if !self.write_record(&self.ours.released(), false) {
            return Released::Retry;
        }
        match self.still().then(|| self.claim_above()).flatten() {
            Some(true) => Released::NotOurs,
            // A listing that fails (or a folder moved) after the write: the record reads
            // released, nothing says otherwise (as the plain release's re-check).
            Some(false) | None => Released::Written,
        }
    }

    /// Writes our record back over `seen` (the record read, not decoding) when every byte of it
    /// is that of our record or of it released (a write of ours landed in part, either way) and
    /// no claim above our epoch exists (of any age): the lease is held, so it is its held record
    /// that goes back (module docs). Whether it reads back so with still no claim above our
    /// epoch, of any age, in the same folder (the pass's verdict on the branch). `before_write`
    /// runs right before the write (a test hook's point).
    pub fn mend_held(&self, seen: &[u8], before_write: &mut dyn FnMut()) -> bool {
        let mine = record::encode_branch(&self.ours.mine);
        let released = record::encode_branch(&self.ours.released());
        let ours = record::provably_ours(seen, &mine, &released)
            || record::provably_ours(seen, &released, &mine);
        ours && self.no_claim_above()
            && {
                before_write();
                self.write_record(&self.ours.mine, false)
            }
            && self.still()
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
        let o = self.ours;
        self.claims(Claims::Branch(&o.branch))
            .ok()
            .map(|c| c.iter().any(|c| c.epoch > o.mine.epoch))
    }

    /// `r` written in place through the folder's handle (our record put back after a failed
    /// write, if `put_back`), unless `leases/` is a link or the folder is no longer where this
    /// site found it: whether it reads back as `r`.
    fn write_record(&self, r: &BranchRecord, put_back: bool) -> bool {
        let leases = self.leases();
        if crate::reserved::no_links(&leases).is_err() || !self.still() {
            return false;
        }
        #[cfg(any(test, feature = "test-hooks"))]
        let failed = super::super::hooks::branch_write_fails(&leases, &self.ours.branch);
        #[cfg(not(any(test, feature = "test-hooks")))]
        let failed = false;
        if failed || self.put(&record::encode_branch(r)).is_err() {
            if put_back {
                let _ = self.put(&record::encode_branch(&self.ours.mine));
            }
            return false;
        }
        matches!(self.read(), Ok(Seen::Valid(v)) if v == *r)
    }
}

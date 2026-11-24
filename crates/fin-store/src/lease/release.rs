//! [`Lease::release`]: a clean close lets go of the lease, so other servers need not wait out
//! staleness (45 s of server time plus confirmation).
//!
//! The release is the holder's last write, a heartbeat with [`LeaseRecord::released`] set:
//! 1. the heartbeat thread is stopped and joined (one still stuck in I/O after
//!    [`super::JOIN_WAIT`]: nothing is released, as after a crash);
//! 2. under the record lock, the same looks a heartbeat takes before writing: not lost (but
//!    see below for a lease lost because its folder moved away from its path), the
//!    self-fence deadline not passed, `lease.json` still names our server id and epoch, and no
//!    claim above our epoch younger than 45 s exists (an unknown age counts as young). They
//!    look in the folder the lease was acquired in, wherever it is now (#629, `super::folder`),
//!    never in another folder put at its path, and it is looked for again right before the
//!    write;
//! 3. the lease is marked lost ("released"), so nothing of it writes again;
//! 4. our record is rewritten in place with `heartbeat + 1` and `released`, then read back.
//!    A torn read-back is rewritten once while no claim above ours exists (as an acquisition
//!    does: a damaged record would need a confirmed takeover); a failed write puts our previous
//!    record back.
//!
//! A lease lost only because its path stopped reaching the folder it was acquired in (a
//! fence or heartbeat then reads another folder's record there, or none: `Status::moved`) may
//! still release: that folder's record was never seen to change, and the release's own looks
//! check it there, within the same self-fence deadline (#629).
//!
//! Anything that fails leaves the record as a held one, and others wait out its staleness as
//! today. A release can never create a second holder: an observer takes a released record only
//! through a fresh claim above every epoch (`Contender::take`), and a release that lands over
//! a newer holder's record (a holder stalled between its fence and its write, the window every
//! heartbeat has too) only makes that holder lose its lease at its next fence.
//!
//! Read-only openers hold no [`Lease`], so they never release anything.

use std::io::ErrorKind;

use super::clock::lock;
use super::record::{self, LeaseRecord, Seen};
use super::{Fence, Inner, Lease, claim, registry};
use crate::fsio;

impl Lease {
    /// Lets go of the lease on a clean close (module docs): `true` if `lease.json` now reads
    /// as released. Either way the lease is gone. Folder I/O: never call it under a database
    /// lock. Dropping a lease (or a crash) releases nothing.
    pub fn release(mut self) -> bool {
        if !self.stop_heartbeat() {
            return false;
        }
        self.inner.release().is_ok()
    }
}

impl Inner {
    fn release(&self) -> Result<(), String> {
        let mut io = lock(&self.io);
        self.releasable()?;
        let server_now = io.clock.now_server_ms(self.now());
        let refused = |f: Fence| match f {
            Fence::Lost(r) | Fence::Unsure(r) => r,
        };
        let dir = match &self.acquired {
            Some(a) => a.locate(&self.dir)?,
            None => self.dir.clone(),
        };
        let path = dir.join(record::FILE);
        self.verify_at(&mut io, &path).map_err(refused)?;
        self.no_newer_claim_in(&dir, server_now).map_err(refused)?;
        self.releasable()?;
        self.set_lost("released by a clean close".to_string());
        #[cfg(any(test, feature = "test-hooks"))]
        self.hang.at(super::HangPoint::ReleaseBeforeWrite);
        crate::reserved::no_links(&dir).map_err(|e| e.to_string())?;
        if let Some(a) = &self.acquired
            && a.locate(&self.dir)? != dir
        {
            return Err("the folder acquired moved while it was being released".to_string());
        }
        let next = LeaseRecord {
            heartbeat: io.last.heartbeat + 1,
            probe_server_ms: server_now.unwrap_or(io.last.probe_server_ms),
            released: true,
            ..io.last.clone()
        };
        let bytes = record::encode(&next);
        #[cfg(any(test, feature = "test-hooks"))]
        self.hang.at(super::HangPoint::ReleaseAtWrite);
        // Through the folder's handle where there is one (`super::folder`), else the path.
        let acquired = self.acquired.as_ref();
        let write = |b: &[u8]| match acquired {
            Some(a) => a.write_record(&path, b),
            None => fsio::write_in_place(&path, b),
        };
        let read = || match acquired {
            Some(a) => a.read_record(&path),
            None => fsio::read_uncached_once(&path),
        };
        if let Err(e) = write(&bytes) {
            if e.kind() != ErrorKind::NotFound {
                let _ = write(&record::encode(&io.last));
            }
            return Err(format!("cannot write lease.json: {e}"));
        }
        let mut seen = record::read_settled_with(&path, &read);
        // The claims are listed by path: only while it still reaches the folder acquired.
        let still_here = || acquired.is_none_or(|a| a.locate(&self.dir).is_ok_and(|d| d == dir));
        if matches!(seen, Ok(Seen::Corrupt(_)))
            && still_here()
            && claim::list(&dir).is_ok_and(|c| c.iter().all(|c| c.epoch <= self.epoch))
            && write(&bytes).is_ok()
        {
            seen = record::read_settled_with(&path, &read);
        }
        match seen {
            Ok(Seen::Valid(r)) if r == next => {
                // The registry knows the folder by its path at the acquisition: a release
                // where the folder went is not that folder's record any more.
                if dir == self.dir {
                    registry::wrote(&self.key, &next);
                }
                io.last = next;
                Ok(())
            }
            other => Err(format!("the released record did not read back: {other:?}")),
        }
    }

    /// Not lost, and the self-fence deadline not passed ([`Inner::deadline`]); but a lease
    /// lost only because its path stopped reaching the folder acquired (`Status::moved`: what
    /// a fence saw there was another folder's record, or none) may still release that folder's
    /// record, after the same looks there, within the same deadline.
    fn releasable(&self) -> Result<(), String> {
        let now = self.now();
        let s = lock(&self.status);
        if s.moved {
            return if now < s.last_ok + self.params.self_fence {
                Ok(())
            } else {
                Err("self-fenced before the release".to_string())
            };
        }
        drop(s);
        self.deadline().map_err(|l| l.reason)
    }
}

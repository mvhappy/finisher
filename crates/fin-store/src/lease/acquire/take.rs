//! [`Contender::take`]: claiming a fresh epoch and writing our record (module docs of
//! [`super`], "Taking").

use std::io::ErrorKind;
use std::path::Path;

use super::super::record::{self, LeaseRecord, Seen};
use super::super::registry;
use super::super::{Lease, LeaseLost, LeaseState, Previous, claim, server_lock};
use super::publish::{create_record, remove_temps, replace_placeholder};
use super::{Contender, Expected};
use crate::fsio;
use fin_core::CoreError;

impl Contender {
    /// One attempt: takes a free lease, our own stopped one, or (where
    /// [`Params::auto_takeover`]) a confirmed-stale one. Otherwise why not: `HeldElsewhere`,
    /// `Stale` (sync folders: ask the user), or `Lost` when the folder cannot be reached.
    /// After success, import before writing (module docs of [`super`]). The epoch claimed is
    /// above the segments under `<dir>/segments/*/` ([`Contender::try_acquire_with`] asks the
    /// caller instead).
    ///
    /// [`Params::auto_takeover`]: super::super::Params::auto_takeover
    pub fn try_acquire(&mut self) -> Result<Lease, LeaseState> {
        let dir = self.dir.clone();
        self.try_acquire_with(&mut || Ok(claim::highest_segment_epoch(&dir)))
    }

    /// `fin project takeover [--confirm]`: like [`Contender::try_acquire`], and also
    /// - with `confirm` on a sync folder: takes the lease whatever its state (the lease is
    ///   advisory there; the user has said the other machine stopped);
    /// - with `confirm` anywhere: replaces a damaged `lease.json`.
    ///
    /// Otherwise `LEASE_TAKEOVER_REFUSED` with `details.reason`: `CONFIRM_REQUIRED` (sync),
    /// `HELD` (a live holder), `STALE_UNCONFIRMED` (looks stopped; the confirming probe comes
    /// ≥ 5 s after the first), `CONTENDED` (another server is acquiring) or `UNAVAILABLE`
    /// (the folder cannot be reached). After success, import before writing.
    pub fn takeover(&mut self, confirm: bool) -> Result<Lease, CoreError> {
        let dir = self.dir.clone();
        self.takeover_with(confirm, &mut || Ok(claim::highest_segment_epoch(&dir)))
    }

    /// Claims a fresh epoch and writes our record over `expected` (module docs); `floor_of_data` is
    /// the highest epoch the project's data uses, asked right before the claim (an error refuses
    /// the claim: `Lost`).
    pub(super) fn take(
        &mut self,
        expected: Expected,
        floor_of_data: &mut dyn FnMut() -> Result<u64, LeaseLost>,
    ) -> Result<Lease, LeaseState> {
        self.evidence = None;
        let leftover = std::mem::take(&mut self.leftover);
        let own_claim = self.own_claim.take();
        // 0. The server-data lock. Busy: another process of this server data holds a lease
        // here, unless the record is one this process wrote (then it is our own lost lease's
        // thread, still stuck in I/O, that keeps it).
        let mut held = self.locked.take();
        if held.is_none()
            && let Some(cfg) = &self.server_lock
        {
            match server_lock::try_lock(&cfg.path) {
                server_lock::Attempt::Locked(h) => held = Some(h),
                server_lock::Attempt::Busy if !leftover => {
                    return Err(LeaseState::HeldElsewhere {
                        holder: "this server, in another process".to_string(),
                        epoch: 0,
                        age_server_ms: None,
                    });
                }
                _ => {}
            }
        }
        let mono = self.params.clock.clone();
        let lost = |reason: String| LeaseState::lost(super::super::LostKind::Unavailable, reason);
        let busy = |holder: String, epoch| LeaseState::HeldElsewhere {
            holder,
            epoch,
            age_server_ms: None,
        };
        let claims = claim::list(&self.dir)
            .map_err(|e| lost(format!("cannot list {}: {e}", self.dir.display())))?;
        let floor = match &expected {
            Expected::Record(r) => r.epoch,
            Expected::Missing | Expected::Placeholder | Expected::Corrupt(_) => 0,
        };
        // 1. Another acquisition in progress.
        let server_now = self
            .counted
            .and_then(|p| super::super::clock::counted_server_ms(&p, mono.now()));
        let stale_ms = i64::try_from(self.params.stale_after.as_millis()).unwrap_or(i64::MAX);
        let in_progress = |c: &claim::ClaimFile| match (server_now, c.server_ms) {
            (Some(now), Some(m)) => now - m <= stale_ms,
            _ => true,
        };
        if let Some(rival) = claims
            .iter()
            .rev()
            .find(|c| c.epoch > floor && Some(c.epoch) != own_claim && in_progress(c))
        {
            let who = claim::owner(&self.dir, rival.epoch)
                .unwrap_or_else(|| "another server (acquiring)".to_string());
            return Err(busy(who, rival.epoch));
        }
        // 2. Claim the one epoch after everything ever used here; a data floor that cannot be
        // read in full claims nothing (it may be too low).
        let data_floor = floor_of_data().map_err(|l| lost(l.reason))?;
        let base = [
            floor,
            claims.last().map_or(0, |c| c.epoch),
            data_floor,
            registry::last_epoch(&registry::key(&self.dir, &self.server_id)).unwrap_or(0),
        ]
        .into_iter()
        .max()
        .unwrap_or(0);
        // A landed claim of ours is adopted (#57) only while the server-data lock proves no
        // other acquisition under our id runs: a free OS lock proves nothing on network or
        // sync storage (`shortcut` off), as for the restart shortcut.
        let adopt = held.is_some() && self.server_lock.as_ref().is_some_and(|c| c.shortcut);
        let claimed = match claim::claim_next_with(
            &self.dir,
            claim::Claims::Project,
            base,
            &self.server_id,
            adopt,
        ) {
            Ok(c) => c,
            // Someone else claimed it from the same view: back off, creating nothing. (A claim
            // of ours that landed while reporting a transient error is adopted by
            // `claim_next_with`, #57, but only while the server-data lock proves it; one naming
            // us here is from an earlier acquisition, or ours without the lock.)
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                let who = match claim::owner(&self.dir, base + 1) {
                    Some(id) if id == self.server_id => {
                        "this server (a claim left by an earlier acquisition)".to_string()
                    }
                    _ => "another server (acquiring)".to_string(),
                };
                return Err(busy(who, base + 1));
            }
            Err(e) => return Err(lost(format!("cannot create a lease claim: {e}"))),
        };
        let epoch = claimed.epoch;
        let back_off = |state: LeaseState| {
            claim::remove(&self.dir, epoch);
            Err(state)
        };
        let stamped = mono.now();
        let Some(stamp) = self.clock.now_server_ms(stamped) else {
            return back_off(lost("no server time: the probe file cannot be read".into()));
        };
        let mine = LeaseRecord::new(&self.server_id, epoch, 0, &self.holder, stamp);
        let bytes = record::encode(&mine);
        let path = self.record_path();
        // Never through a link (`crate::reserved`): a linked `.finisher` is not this folder.
        if let Err(e) = crate::reserved::no_links(&self.dir) {
            return back_off(lost(format!("cannot write lease.json: {e}")));
        }
        // 3. Unchanged since judged? 4. Then write.
        let wrote = match (&expected, record::read(&path)) {
            (Expected::Missing, Ok(Seen::Missing)) => create_record(&self.dir, &path, &bytes),
            (Expected::Placeholder, Ok(Seen::Placeholder)) => {
                replace_placeholder(&self.dir, &path, &bytes)
            }
            (Expected::Record(r), Ok(Seen::Valid(now))) if now == *r => {
                fsio::write_in_place(&path, &bytes)
            }
            (Expected::Corrupt(b), Ok(Seen::Corrupt(now))) if now == *b => {
                fsio::write_in_place(&path, &bytes)
            }
            (_, Ok(seen)) => return back_off(changed(seen)),
            (_, Err(e)) => {
                return back_off(busy(format!("unknown (lease.json is unreadable: {e})"), 0));
            }
        };
        match wrote {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                return back_off(busy("another server".into(), epoch));
            }
            Err(e) => {
                // An in-place write that failed may have landed in part. Put back what was
                // there, so the folder is as it was judged (a torn record would read as
                // damaged to everyone, and damaged records need a confirmed takeover).
                // A record we were creating is not in place when `create_record` fails (a
                // publish that landed despite an error is recognised there as success).
                restore(&path, &expected);
                return back_off(lost(format!("cannot write lease.json: {e}")));
            }
        }
        #[cfg(any(test, feature = "test-hooks"))]
        if let Some(f) = self.after_write.take() {
            f(&self.dir);
        }
        // 5. Read back. Anything but our record: remove our claim (a young orphan claim
        // would hold others off for 45 s). A torn read-back that is provably our write landed
        // in part (every byte ours or what was there before: another server's record, its
        // claim perhaps hidden from our listing, differs from both), while no claim above ours
        // is visible, is rewritten once rather than left as a damaged record, which would need
        // a confirmed takeover.
        let prev: Vec<u8> = match &expected {
            Expected::Record(r) => record::encode(r).to_vec(),
            Expected::Corrupt(b) => b.clone(),
            Expected::Missing | Expected::Placeholder => Vec::new(),
        };
        let mut seen = record::read(&path);
        if matches!(&seen, Ok(Seen::Corrupt(b)) if record::provably_ours(b, &prev, &bytes))
            && crate::reserved::no_links(&self.dir).is_ok()
            && claim::list(&self.dir).is_ok_and(|c| c.iter().all(|c| c.epoch <= epoch))
            && fsio::write_in_place(&path, &bytes).is_ok()
        {
            seen = record::read(&path);
        }
        match seen {
            Ok(Seen::Valid(r)) if r == mine => {}
            Ok(seen) => return back_off(changed(seen)),
            Err(e) => return back_off(lost(format!("lease.json is unreadable: {e}"))),
        }
        // A claim above ours, of any age, means a later acquirer won while we stalled between
        // our checks and our write (a create that took longer than staleness, an in-place
        // takeover held up): our record may lie over its record, so it is not trusted, and we
        // back off. That holder then loses at its next fence, and the next acquirer claims
        // above both (#55 review F6). A claim the listing still hides (Windows, up to 9.9 s
        // after it was made) is not seen here: then our record stands for now, and the next
        // fence (a heartbeat or a check, whose claim listing sees it once visible) loses it.
        match claim::list(&self.dir) {
            Ok(c) => {
                if let Some(above) = c.iter().rev().find(|c| c.epoch > epoch) {
                    let who = claim::owner(&self.dir, above.epoch)
                        .unwrap_or_else(|| "another server (acquiring)".to_string());
                    return back_off(busy(who, above.epoch));
                }
            }
            Err(e) => return back_off(lost(format!("cannot list {}: {e}", self.dir.display()))),
        }
        // 6. What this acquisition replaced, for the owner's ordering rule (module docs of
        // [`super`]), before the claims below ours are gone.
        let previous = Previous {
            record: match &expected {
                Expected::Record(r) => Some(r.server_id.clone()),
                Expected::Missing | Expected::Placeholder | Expected::Corrupt(_) => None,
            },
            damaged: matches!(expected, Expected::Corrupt(_)),
            claims: claims
                .iter()
                .filter(|c| c.epoch < epoch)
                .map(|c| (c.epoch, claim::owner(&self.dir, c.epoch)))
                .collect(),
        };
        claim::remove_below(&self.dir, epoch);
        remove_temps(&self.dir);
        Ok(Lease::start(
            &self.dir,
            &self.server_id,
            self.params.clone(),
            self.clock.clone(),
            mine,
            stamped,
            previous,
            held,
        ))
    }
}

/// Best effort: `lease.json` back to what it was before our failed in-place write.
fn restore(path: &Path, expected: &Expected) {
    if crate::reserved::no_links(path.parent().unwrap_or(path)).is_err() {
        return;
    }
    let _ = match expected {
        Expected::Record(r) => fsio::write_in_place(path, &record::encode(r)),
        Expected::Corrupt(b) => fsio::write_in_place(path, b),
        Expected::Missing | Expected::Placeholder => Ok(()),
    };
}

/// `lease.json` changed between judging and writing.
fn changed(seen: Seen) -> LeaseState {
    let (holder, epoch) = match seen {
        Seen::Valid(r) => (r.holder, r.epoch),
        Seen::Missing => ("unknown (lease.json is missing)".to_string(), 0),
        Seen::Placeholder => ("unknown (lease.json is empty)".to_string(), 0),
        Seen::Corrupt(_) => ("unknown (lease.json is damaged)".to_string(), 0),
    };
    LeaseState::HeldElsewhere {
        holder,
        epoch,
        age_server_ms: None,
    }
}

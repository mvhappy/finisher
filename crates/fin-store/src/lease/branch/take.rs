//! [`BranchContender::take`]: claiming a fresh epoch of the branch and writing our record over
//! the branch's own record and claims in `leases/` (spec §3.5 "Claims and epochs", per branch
//! by §4.9.3; the record's first publish is `super::super::publish`'s).

use std::io::ErrorKind;
use std::path::Path;
use std::sync::Arc;

use super::super::claim;
use super::super::clock::counted_server_ms;
use super::super::publish::{create_record, remove_old_temps, replace_placeholder};
use super::super::record::{self, BranchRecord, Seen};
use super::super::registry;
use super::super::scheduler::Handle;
use super::super::{LeaseLost, LeaseState, Previous};
use super::{BranchContender, BranchLease, Expected};
use crate::fsio;

impl BranchContender {
    /// Claims a fresh epoch of the branch and writes our record over `expected`;
    /// `floor_of_data` is the highest epoch the branch's data uses, asked right before the
    /// claim (an error claims nothing: `Lost`).
    pub(super) fn take(
        &mut self,
        expected: Expected,
        floor_of_data: &mut dyn FnMut() -> Result<u64, LeaseLost>,
        sched: &Arc<Handle>,
    ) -> Result<BranchLease, LeaseState> {
        self.evidence = None;
        // Our own newest claim beside a missing record, lost to this server (`own_lost`): no
        // acquisition in progress, so step 1 does not back off for it (as the project's).
        let own_claim = self.own_lost.take().map(|(epoch, _)| epoch);
        let mono = self.params.clock.clone();
        let lost = |reason: String| LeaseState::lost(super::super::LostKind::Unavailable, reason);
        let busy = |holder: String, epoch| LeaseState::HeldElsewhere {
            holder,
            epoch,
            age_server_ms: None,
        };
        // `leases/` is made here, never `.finisher/` (a project folder that vanished must not
        // come back empty), and never through a link (`crate::reserved`).
        if let Err(e) = crate::reserved::no_links(&self.dot) {
            return Err(lost(format!("cannot write {}: {e}", self.dir.display())));
        }
        match std::fs::create_dir(&self.dir) {
            Err(e) if e.kind() != ErrorKind::AlreadyExists => {
                return Err(lost(format!("cannot create {}: {e}", self.dir.display())));
            }
            _ => {}
        }
        let claims = self.list_claims().map_err(lost)?;
        let floor = match &expected {
            Expected::Record(r) => r.epoch,
            Expected::Missing | Expected::Placeholder | Expected::Corrupt(_) => 0,
        };
        // 1. Another acquisition of this branch in progress.
        let server_now = self.counted.and_then(|p| counted_server_ms(&p, mono.now()));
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
            return Err(busy(self.owner(rival.epoch), rival.epoch));
        }
        // 2. Claim the one epoch after everything ever used for this branch.
        let data_floor = floor_of_data().map_err(|l| lost(l.reason))?;
        let base = [
            floor,
            claims.last().map_or(0, |c| c.epoch),
            data_floor,
            registry::last_epoch(&self.key()).unwrap_or(0),
        ]
        .into_iter()
        .max()
        .unwrap_or(0);
        let claimed = match claim::claim_next_in(&self.dir, self.claims(), base, &self.own) {
            Ok(c) => c,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                let who = match claim::owner_in(&self.dir, self.claims(), base + 1) {
                    Some(id) if id == self.own => {
                        "this server (a claim left by an earlier acquisition)".to_string()
                    }
                    _ => "another server (acquiring)".to_string(),
                };
                return Err(busy(who, base + 1));
            }
            Err(e) => return Err(lost(format!("cannot create a lease claim: {e}"))),
        };
        let epoch = claimed.epoch;
        #[cfg(any(test, feature = "test-hooks"))]
        let after_write = self.after_write.take();
        let back_off = |state: LeaseState| {
            claim::remove_in(&self.dir, self.claims(), epoch);
            Err(state)
        };
        let stamped = mono.now();
        let Some(stamp) = self.clock.now_server_ms(stamped) else {
            return back_off(lost("no server time: the probe file cannot be read".into()));
        };
        let mine = BranchRecord {
            relay_for: self.relay_for.clone(),
            ..BranchRecord::new(&self.own, &self.run, epoch, &self.own, stamp)
        };
        let bytes = record::encode_branch(&mine);
        let path = self.record_path();
        if let Err(e) = crate::reserved::no_links(&self.dir) {
            return back_off(lost(format!("cannot write {}: {e}", path.display())));
        }
        // 3. Unchanged since judged? 4. Then write.
        let wrote = match (&expected, self.read_record()) {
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
                return back_off(busy(
                    format!("unknown (the branch's record is unreadable: {e})"),
                    0,
                ));
            }
        };
        match wrote {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                return back_off(busy("another server".into(), epoch));
            }
            Err(e) => {
                restore(&path, &expected);
                return back_off(lost(format!("cannot write {}: {e}", path.display())));
            }
        }
        #[cfg(any(test, feature = "test-hooks"))]
        if let Some(f) = after_write {
            f(&self.dir);
        }
        // 5. Read back; a torn read-back provably ours, with no claim above ours, is
        // rewritten once (as the project's).
        let prev: Vec<u8> = match &expected {
            Expected::Record(r) => record::encode_branch(r).to_vec(),
            Expected::Corrupt(b) => b.clone(),
            Expected::Missing | Expected::Placeholder => Vec::new(),
        };
        let mut seen = self.read_record();
        if matches!(&seen, Ok(Seen::Corrupt(b)) if record::provably_ours(b, &prev, &bytes))
            && crate::reserved::no_links(&self.dir).is_ok()
            && self
                .list_claims()
                .is_ok_and(|c| c.iter().all(|c| c.epoch <= epoch))
            && fsio::write_in_place(&path, &bytes).is_ok()
        {
            seen = self.read_record();
        }
        match seen {
            Ok(Seen::Valid(r)) if r == mine => {}
            Ok(seen) => return back_off(changed(seen)),
            Err(e) => return back_off(lost(format!("the branch's record is unreadable: {e}"))),
        }
        // A claim above ours, of any age: a later acquirer won while we stalled.
        match self.list_claims() {
            Ok(c) => {
                if let Some(above) = c.iter().rev().find(|c| c.epoch > epoch) {
                    return back_off(busy(self.owner(above.epoch), above.epoch));
                }
            }
            Err(e) => return back_off(lost(e)),
        }
        // 6. What this acquisition replaced, before the claims below ours are gone.
        let previous = Previous {
            record: match &expected {
                Expected::Record(r) => Some(r.server_id.clone()),
                Expected::Missing | Expected::Placeholder | Expected::Corrupt(_) => None,
            },
            damaged: matches!(expected, Expected::Corrupt(_)),
            released: matches!(&expected, Expected::Record(r) if r.released),
            claims: claims
                .iter()
                .filter(|c| c.epoch < epoch)
                .map(|c| (c.epoch, claim::owner_in(&self.dir, self.claims(), c.epoch)))
                .collect(),
        };
        claim::remove_below_in(&self.dir, self.claims(), epoch);
        // `leases/` is every branch's: another branch's publish may be staging right now.
        remove_old_temps(&self.dir, server_now, stale_ms);
        // The table may have passed its deadline during this I/O (#861): the lease would be
        // lost from the start there, so it goes to the successor `join` makes.
        let sched = match sched.deadline() {
            Ok(()) => sched.clone(),
            Err(_) => self.join().unwrap_or_else(|_| sched.clone()),
        };
        Ok(BranchLease::start(
            &self.dot,
            &self.branch,
            mine,
            previous,
            self.params.clone(),
            self.clock.clone(),
            stamped,
            sched,
            self.activity.clone(),
        ))
    }

    fn owner(&self, epoch: u64) -> String {
        claim::owner_in(&self.dir, self.claims(), epoch)
            .unwrap_or_else(|| "another server (acquiring)".to_string())
    }
}

/// Best effort: the branch's record back to what it was before our failed in-place write.
fn restore(path: &Path, expected: &Expected) {
    if crate::reserved::no_links(path.parent().unwrap_or(path)).is_err() {
        return;
    }
    let _ = match expected {
        Expected::Record(r) => fsio::write_in_place(path, &record::encode_branch(r)),
        Expected::Corrupt(b) => fsio::write_in_place(path, b),
        Expected::Missing | Expected::Placeholder => Ok(()),
    };
}

/// The branch's record changed between judging and writing.
fn changed(seen: Seen<BranchRecord>) -> LeaseState {
    let (holder, epoch) = match seen {
        Seen::Valid(r) => (r.holder, r.epoch),
        Seen::Missing => ("unknown (the branch's record is missing)".to_string(), 0),
        Seen::Placeholder => ("unknown (the branch's record is empty)".to_string(), 0),
        Seen::Corrupt(_) => ("unknown (the branch's record is damaged)".to_string(), 0),
    };
    LeaseState::HeldElsewhere {
        holder,
        epoch,
        age_server_ms: None,
    }
}

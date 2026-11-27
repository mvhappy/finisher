//! Relay leases (spec 4 §4.9.4 "The receiving server"; U2 stage 3 Task 9): the lease of a
//! branch whose effective appender is a device not claimed in this folder's `devices/` is held
//! as a relay for it, its record naming that device (`relayFor`).
//!
//! - **Only a test hook acquires one in stage 3** ([`Store::acquire_relay_for_test`]): the
//!   branches a relay holds are imported by sub-project 12's push, which calls
//!   [`Store::acquire_relay`]. Every other acquisition (a write's, an export's, the restart
//!   shortcut's, a compaction run's, a takeover's) writes no `relayFor`, whatever the branch's
//!   appender.
//! - **Not authority** (§4.9.4 "Leases are not authority"): a relay lease fences writers in
//!   this folder as any lease does and exports and compacts the branch's committed records
//!   (stage 2's rule for `REMOTE_OWNER` branches); local writes to the branch stay
//!   `PROJECT_READ_ONLY` `REMOTE_OWNER` (`crate::write`'s precedence, unchanged). A lease
//!   takeover writes no transfer.
//! - **Set at the acquisition**, from the appender then in force: a transfer that makes the
//!   appender local changes the lease held in nothing, and the next acquisition writes none.

use crate::lease::authority::{Holder, LeaseScope};
use crate::{Store, StoreError};

impl Store {
    /// One attempt at `branch`'s lease as a relay for its effective appender, when that is a
    /// device not claimed here (module docs); else an ordinary attempt. A lease held already
    /// is kept as it is (never rewritten). Whether it is held after. The block the
    /// acquisition arms is lifted as a write's is ([`Store::acquire_lifting`]).
    #[cfg_attr(
        not(any(test, feature = "test-hooks")),
        expect(dead_code, reason = "sub-project 12's push acquires relay leases")
    )]
    pub(crate) fn acquire_relay(&mut self, branch: &str) -> Result<bool, StoreError> {
        let id = self.branch_or_raw(branch);
        let relay = self.authority().relay_for(&self.conn, &id)?;
        let Some(device) = relay.filter(|_| !self.holds(&id)) else {
            self.acquire_lifting(std::slice::from_ref(&id), false)?;
            return Ok(self.holds(&id));
        };
        // This attempt's contender relays; the branch's ordinary one (and its evidence) comes
        // back after it, so no later attempt relays.
        let ordinary = self.ctl.contenders.remove(&id);
        let who = Holder::new(self.server_id.clone())
            .in_project(&self.project_id)
            .with_activity(&self.ctl.activity(&id))
            .relaying(&device);
        let relaying = self
            .ctl
            .authority
            .contender(&LeaseScope::Branch(id.clone()), &who);
        self.ctl.contenders.insert(id.clone(), relaying);
        let r = self.acquire_lifting(std::slice::from_ref(&id), false);
        self.ctl.contenders.remove(&id);
        if let Some(c) = ordinary.filter(|_| !self.holds(&id)) {
            self.ctl.contenders.insert(id.clone(), c);
        }
        r?;
        Ok(self.holds(&id))
    }

    /// Test hook: [`Store::acquire_relay`] (stage 3's only way to a relay lease).
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn acquire_relay_for_test(&mut self, branch: &str) -> bool {
        self.acquire_relay(branch).unwrap_or(false)
    }

    /// Test hook: lets go of `branch`'s lease now, whatever the branch still has to export
    /// (a branch a push imported is left so, with no lease of this server).
    #[cfg(any(test, feature = "test-hooks"))]
    #[doc(hidden)]
    pub fn release_for_test(&mut self, branch: &str) {
        let id = self.branch_or_raw(branch);
        self.release_taken_by(&[id], "released by a test", false);
    }
}

//! The lease's part of the status and of read-only (spec 4 §4.9.3 "Read-only becomes per
//! branch", "Status").

use super::ProjectStatus;
use crate::Store;
use crate::import::ReadOnlyReason;
use crate::lease::{LeaseState, LostKind};
use crate::tick::Gate;

impl Store {
    /// The lease's reason for the project (`status.readOnly`): `main`'s (until U2 stage 3
    /// Task 8 gives every branch its own in status).
    pub(crate) fn lease_read_only(&self) -> Option<ReadOnlyReason> {
        self.lease_read_only_of(crate::MAIN)
    }

    /// `branch`'s lease reason (spec 4 §4.9.3; U2 stage 3 Task 6). Held: `CATCHING_UP` while
    /// the ordering rule blocks. Not held: what its last attempt found (`LEASE_HELD` held or
    /// stale elsewhere; `LEASE_LOST` lost by evidence, the self-fence, an unreachable folder),
    /// and nothing when it was never taken or was released (the next write takes it).
    pub(crate) fn lease_read_only_of(&self, branch: &str) -> Option<ReadOnlyReason> {
        if self.holds(branch) {
            return self.gate_read_only();
        }
        match self.lease_state_of(branch) {
            LeaseState::HeldElsewhere { .. } | LeaseState::Stale { .. } => {
                Some(ReadOnlyReason::LeaseHeld)
            }
            LeaseState::Lost {
                kind: LostKind::NotTaken | LostKind::Released | LostKind::IdleReleased,
                ..
            } => self.gate_read_only(),
            LeaseState::Lost { .. } => Some(ReadOnlyReason::LeaseLost),
            LeaseState::Held { .. } => self.gate_read_only(),
        }
    }

    /// `CATCHING_UP` while the ordering rule blocks after an acquisition (one gate until U2
    /// stage 3 Task 7).
    pub(crate) fn gate_read_only(&self) -> Option<ReadOnlyReason> {
        match self.ctl.gate() {
            Gate::Open => None,
            Gate::Pending { .. } => Some(ReadOnlyReason::CatchingUp),
        }
    }
}

/// `status` without what changes on every poll.
pub(super) fn stable(s: &ProjectStatus) -> ProjectStatus {
    let mut s = s.clone();
    if let LeaseState::HeldElsewhere { age_server_ms, .. } = &mut s.lease {
        *age_server_ms = None;
    }
    s
}

//! [`FixedLease`]: a test lease at a fixed epoch, held or lost, with no I/O and no heartbeat
//! (`Store::set_test_lease`, and authority doubles in tests).

use std::any::Any;
use std::sync::Arc;
use std::time::Duration;

use super::authority::{HeldLease, LeaseFence};
use super::{LeaseLost, LeaseState, Previous};

/// Test hook: a lease at `epoch`, held or lost, with no I/O and no heartbeat
/// (`Store::set_test_lease`, and authority doubles in tests).
#[derive(Debug, Clone, Default)]
pub struct FixedLease {
    epoch: u64,
    held: bool,
    previous: Previous,
}

impl FixedLease {
    pub fn new(epoch: u64, held: bool) -> FixedLease {
        FixedLease {
            epoch,
            held,
            previous: Previous::default(),
        }
    }

    fn lost() -> LeaseLost {
        LeaseLost {
            transient: false,
            reason: "the test lease is lost".to_string(),
        }
    }

    fn checked(epoch: u64, held: bool) -> Result<u64, LeaseLost> {
        if held { Ok(epoch) } else { Err(Self::lost()) }
    }
}

impl HeldLease for FixedLease {
    fn epoch(&self) -> u64 {
        self.epoch
    }

    fn check(&self) -> Result<u64, LeaseLost> {
        Self::checked(self.epoch, self.held)
    }

    fn quick_check(&self) -> Result<u64, LeaseLost> {
        self.check()
    }

    fn check_recent(&self, _max_age: Duration) -> Result<u64, LeaseLost> {
        self.check()
    }

    fn state(&self) -> LeaseState {
        match self.check() {
            Ok(epoch) => LeaseState::Held { epoch },
            Err(l) => LeaseState::Lost { reason: l.reason },
        }
    }

    fn previous(&self) -> &Previous {
        &self.previous
    }

    /// Nothing to mark: as dropping it.
    fn release(self: Box<Self>) -> bool {
        false
    }

    fn fence(&self) -> Arc<dyn LeaseFence> {
        Arc::new(FixedFence {
            epoch: self.epoch,
            held: self.held,
        })
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// A [`FixedLease`]'s fence: its values, copied (the fence of a test lease matches any test
/// lease with the same values).
struct FixedFence {
    epoch: u64,
    held: bool,
}

impl LeaseFence for FixedFence {
    fn check(&self) -> Result<u64, LeaseLost> {
        FixedLease::checked(self.epoch, self.held)
    }

    fn quick_check(&self) -> Result<u64, LeaseLost> {
        self.check()
    }

    fn is(&self, lease: &dyn HeldLease) -> bool {
        lease
            .as_any()
            .downcast_ref::<FixedLease>()
            .is_some_and(|l| l.epoch == self.epoch && l.held == self.held)
    }
}

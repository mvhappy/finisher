//! The test hooks of a write's folder phase (`super`): each runs without the store, at a step.

use crate::Store;

/// Where a test hook holds a write's folder phase ([`Store::on_next_write_phase_for_test`]):
/// each runs without the store.
#[cfg(any(test, feature = "test-hooks"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhaseStep {
    /// Before the attempts' folder I/O (a phase that acquires).
    Acquire,
    /// Inside D2's pass: after its plan, before its read (a phase that runs one).
    Pass,
    /// Before the full fences (a phase with a held target).
    Fence,
}

pub(super) type Hook = Option<Box<dyn FnOnce() + Send>>;

#[cfg(any(test, feature = "test-hooks"))]
#[derive(Default)]
pub(super) struct PhaseHooks {
    acquire: Hook,
    pass: Hook,
    fence: Hook,
}

impl Store {
    #[cfg(any(test, feature = "test-hooks"))]
    pub(super) fn phase_hook(&mut self, at: PhaseHookAt) -> Hook {
        let h = &mut self.writes.hooks;
        match at {
            PhaseHookAt::Acquire => h.acquire.take(),
            PhaseHookAt::Pass => h.pass.take(),
            PhaseHookAt::Fence => h.fence.take(),
        }
    }

    #[cfg(not(any(test, feature = "test-hooks")))]
    pub(super) fn phase_hook(&mut self, _at: PhaseHookAt) -> Hook {
        None
    }

    /// Test hook: the next write's folder phase runs `f` at `step`, without the store.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn on_next_write_phase_for_test(
        &mut self,
        step: PhaseStep,
        f: impl FnOnce() + Send + 'static,
    ) {
        let h = &mut self.writes.hooks;
        let slot = match step {
            PhaseStep::Acquire => &mut h.acquire,
            PhaseStep::Pass => &mut h.pass,
            PhaseStep::Fence => &mut h.fence,
        };
        *slot = Some(Box::new(f));
    }
}

/// Which hook a step takes (the test hooks' steps, also without them).
#[derive(Clone, Copy)]
pub(super) enum PhaseHookAt {
    Acquire,
    Pass,
    Fence,
}

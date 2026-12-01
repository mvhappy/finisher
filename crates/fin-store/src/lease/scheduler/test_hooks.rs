//! Test hooks of a table ([`super::Handle`]): failing beats, running code at set points of a
//! beat or a pass, and waiting for beats.

use super::super::clock::lock;
use super::Handle;

/// How long a wait below blocks at most. Only a guard against a hang: what a test asserts is
/// what the thread did (counted in steps and attempts), never how long it took, so a loaded
/// host only makes the wait longer (#859).
const HANG_GUARD: std::time::Duration = std::time::Duration::from_secs(60);

impl Handle {
    /// Test hook: the next `n` beats fail before touching the folder (`u32::MAX`: all).
    #[doc(hidden)]
    pub fn fail_beats(&self, n: u32) {
        lock(&self.shared.state).fail_next = n;
    }

    /// Test hook: the next beat runs `f` between its write and its read-back.
    #[doc(hidden)]
    pub fn before_next_read_back(&self, f: impl FnOnce() + Send + 'static) {
        lock(&self.shared.hooks).before_read_back = Some(Box::new(f));
    }

    /// Test hook: the next fence pass runs `f` after its I/O, before it is applied.
    #[doc(hidden)]
    pub fn during_next_pass(&self, f: impl FnOnce() + Send + 'static) {
        lock(&self.shared.hooks).during_pass = Some(Box::new(f));
    }

    /// Test hook: the next fence pass a lease's own fence runs (a write's, or the store's
    /// re-check), never the beat's, runs `f` after its I/O, before it is applied.
    #[doc(hidden)]
    pub fn during_next_fence_pass(&self, f: impl FnOnce() + Send + 'static) {
        lock(&self.shared.hooks).during_fence_pass = Some(Box::new(f));
    }

    /// Test hook: the next pass to mend a lease's torn record runs `f` right before it writes
    /// (after its looks: the record provably ours, no claim above, the lease held).
    #[doc(hidden)]
    pub fn before_next_mend_write(&self, f: impl FnOnce() + Send + 'static) {
        lock(&self.shared.hooks).before_mend_write = Some(Box::new(f));
    }

    /// Test hook: the next release step 5 writes (a let-go or an idle release, or the mend of
    /// our own torn release) runs `f` right before its write, after its looks.
    #[doc(hidden)]
    pub fn before_next_release_write(&self, f: impl FnOnce() + Send + 'static) {
        lock(&self.shared.hooks).before_release_write = Some(Box::new(f));
    }

    /// Test hook: waits until step 5 has run `n` more times, or the table's thread ended.
    /// Counted from now: a step that already ran (that of the poll a test just waited a beat
    /// out of, say) does not count, and with the table empty step 5 does not run at all, so a
    /// test waiting for the step after a beat uses [`Handle::wait_step_after_attempt`].
    #[doc(hidden)]
    pub fn wait_idle_steps(&self, n: u64) {
        let s = lock(&self.shared.state);
        let until = s.steps + n;
        let (s, _) = self
            .shared
            .wake
            .wait_timeout_while(s, HANG_GUARD, |s| s.steps < until && !s.exited)
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        assert!(s.steps >= until || s.exited, "step 5 did not run");
    }

    /// Test hook: [`Handle::wait_idle_steps`] that also ends once the table holds no lease
    /// (step 5 no longer runs then: an idle release that emptied it, say). A test that moves a
    /// fake clock a second at a time and waits for this after each move has every table judge
    /// every second, the idle window's start and end among them, however late its thread runs.
    #[doc(hidden)]
    pub fn wait_idle_steps_while_held(&self, n: u64) {
        let s = lock(&self.shared.state);
        let until = s.steps + n;
        let (s, _) = self
            .shared
            .wake
            .wait_timeout_while(s, HANG_GUARD, |s| {
                s.steps < until && !s.exited && !s.leases.is_empty()
            })
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        assert!(
            s.steps >= until || s.exited || s.leases.is_empty(),
            "step 5 did not run"
        );
    }

    /// Test hook: waits until the poll that made beat attempt `n` (passed plus failed) has run
    /// its step 5 too, or the table is fenced (its thread ends before step 5) or ended. Unlike
    /// [`Handle::wait_idle_steps`] after [`Handle::wait_attempts`], it holds however late the
    /// test looks: that step may have run already, and may be the last (an idle release that
    /// empties the table).
    #[doc(hidden)]
    pub fn wait_step_after_attempt(&self, n: u64) {
        let s = lock(&self.shared.state);
        let (s, _) = self
            .shared
            .wake
            .wait_timeout_while(s, HANG_GUARD, |s| {
                s.stepped < n && s.lost.is_none() && !s.exited
            })
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        assert!(
            s.stepped >= n || s.lost.is_some() || s.exited,
            "step 5 did not run after beat attempt {n}"
        );
    }

    /// Test hook: waits until beats passed plus beats failed reach `n`, or the table is
    /// fenced; the number reached.
    #[doc(hidden)]
    pub fn wait_attempts(&self, n: u64) -> u64 {
        let s = lock(&self.shared.state);
        let (s, _) = self
            .shared
            .wake
            .wait_timeout_while(s, HANG_GUARD, |s| {
                s.beats + s.failed < n && s.lost.is_none()
            })
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        s.beats + s.failed
    }

    /// Test hook: waits until step 5 has written the release of `n` leases let go in all
    /// ([`Handle::released`]), or the table is fenced or ended (then it panics: never released).
    #[doc(hidden)]
    pub fn wait_released(&self, n: u64) {
        let s = lock(&self.shared.state);
        let (s, _) = self
            .shared
            .wake
            .wait_timeout_while(s, HANG_GUARD, |s| {
                s.released < n && s.lost.is_none() && !s.exited
            })
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        assert!(
            s.released >= n,
            "step 5 released {} of {n} leases let go",
            s.released
        );
    }
}

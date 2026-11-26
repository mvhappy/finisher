//! Test hooks of a table ([`super::Handle`]): failing beats, running code at set points of a
//! beat or a pass, and waiting for beats.

use super::super::clock::lock;
use super::Handle;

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

    /// Test hook: waits (real time, up to 5 s) until step 5 has run `n` more times, or the
    /// table's thread ended.
    #[doc(hidden)]
    pub fn wait_idle_steps(&self, n: u64) {
        let s = lock(&self.shared.state);
        let until = s.steps + n;
        let (s, _) = self
            .shared
            .wake
            .wait_timeout_while(s, std::time::Duration::from_secs(5), |s| {
                s.steps < until && !s.exited
            })
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        assert!(s.steps >= until || s.exited, "step 5 did not run");
    }

    /// Test hook: waits (real time, up to 5 s) until beats passed plus beats failed reach
    /// `n`, or the table is fenced; the number reached.
    #[doc(hidden)]
    pub fn wait_attempts(&self, n: u64) -> u64 {
        let s = lock(&self.shared.state);
        let (s, _) = self
            .shared
            .wake
            .wait_timeout_while(s, std::time::Duration::from_secs(5), |s| {
                s.beats + s.failed < n && s.lost.is_none()
            })
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        s.beats + s.failed
    }
}

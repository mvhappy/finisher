//! Test hooks (feature `test-hooks`): count the `mmap` calls this thread made, force the copy
//! path of [`crate::commit_output`], run a callback between its checks and its rename (to swap
//! the file under it), force the `link` + `unlink` fallback of a no-replace commit, watch a
//! copy's cancel checks, and throttle copies. Per thread, except the throttle (process-wide: a
//! napi commit runs on a libuv pool thread its test cannot reach). Without the feature every hook
//! is inert.

#[cfg(feature = "test-hooks")]
mod imp {
    use std::cell::RefCell;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Duration;

    #[derive(Default)]
    struct State {
        maps: u64,
        force_copy: bool,
        force_link: bool,
        before_rename: Option<Box<dyn FnMut()>>,
        on_chunk: Option<Box<dyn FnMut(u64)>>,
    }

    thread_local! { static STATE: RefCell<State> = RefCell::default(); }

    /// Bytes a second every copy may move (0: unthrottled), on every thread.
    static THROTTLE: AtomicU64 = AtomicU64::new(0);

    /// The `mmap` calls this thread made so far (writers' and sealed readers').
    pub fn mmap_calls() -> u64 {
        STATE.with(|s| s.borrow().maps)
    }

    /// From now on, on this thread, `commit_output` copies as if the volumes differed.
    pub fn force_copy(on: bool) {
        STATE.with(|s| s.borrow_mut().force_copy = on);
    }

    /// From now on, on this thread, a no-replace commit takes the `link` + `unlink` fallback as
    /// if the file system refused `RENAME_NOREPLACE` / `RENAME_EXCL` (unix).
    pub fn force_link_fallback(on: bool) {
        STATE.with(|s| s.borrow_mut().force_link = on);
    }

    /// Runs `f` once, in the next `commit_output` on this thread, after its checks and before
    /// its rename or copy.
    pub fn before_rename(f: impl FnMut() + 'static) {
        STATE.with(|s| s.borrow_mut().before_rename = Some(Box::new(f)));
    }

    /// Runs `f` with the offset of each cancel check of a copy on this thread (every 8 MiB),
    /// before the check; replaces the previous one.
    pub fn on_copy_chunk(f: impl FnMut(u64) + 'static) {
        STATE.with(|s| s.borrow_mut().on_chunk = Some(Box::new(f)));
    }

    /// Every copy, on every thread, moves at most `bytes_per_second` (0: no limit).
    pub fn throttle_copy(bytes_per_second: u64) {
        THROTTLE.store(bytes_per_second, Ordering::Relaxed);
    }

    pub(crate) fn count_map() {
        STATE.with(|s| s.borrow_mut().maps += 1);
    }

    pub(crate) fn copy_forced() -> bool {
        STATE.with(|s| s.borrow().force_copy)
    }

    #[cfg_attr(windows, allow(dead_code))]
    pub(crate) fn link_fallback_forced() -> bool {
        STATE.with(|s| s.borrow().force_link)
    }

    pub(crate) fn run_before_rename() {
        let f = STATE.with(|s| s.borrow_mut().before_rename.take());
        if let Some(mut f) = f {
            f();
        }
    }

    pub(crate) fn copy_chunk(at: u64) {
        let f = STATE.with(|s| s.borrow_mut().on_chunk.take());
        if let Some(mut f) = f {
            f(at);
            STATE.with(|s| {
                let mut s = s.borrow_mut();
                if s.on_chunk.is_none() {
                    s.on_chunk = Some(f);
                }
            });
        }
    }

    pub(crate) fn throttle(bytes: u64) {
        let rate = THROTTLE.load(Ordering::Relaxed);
        if rate > 0 {
            std::thread::sleep(Duration::from_secs_f64(bytes as f64 / rate as f64));
        }
    }
}

#[cfg(not(feature = "test-hooks"))]
mod imp {
    pub(crate) fn count_map() {}

    pub(crate) fn copy_forced() -> bool {
        false
    }

    #[cfg_attr(windows, allow(dead_code))]
    pub(crate) fn link_fallback_forced() -> bool {
        false
    }

    pub(crate) fn run_before_rename() {}

    pub(crate) fn copy_chunk(_at: u64) {}

    pub(crate) fn throttle(_bytes: u64) {}
}

#[cfg(feature = "test-hooks")]
pub use imp::*;
#[cfg(not(feature = "test-hooks"))]
pub(crate) use imp::*;

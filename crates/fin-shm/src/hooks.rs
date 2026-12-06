//! Test hooks (feature `test-hooks`): count the `mmap` calls this thread made, force the copy
//! path of [`crate::commit_output`], run a callback between its checks and its rename (to swap
//! the file under it), between a confined commit's walk and its move (to swap a folder) or after
//! its walk holds a given folder (Windows: to set a mount point in place on it while empty),
//! force the `link` + `unlink` fallback of a no-replace commit, watch a copy's cancel checks,
//! throttle copies or fail their writes, and fail the full sync of a file (`F_FULLFSYNC`, Apple)
//! and count the plain `fsync` that replaces it, and act as in an AppContainer (Windows: the
//! job-directory anchor, #870) and refuse final-path queries or the drive letters' device query
//! (Windows, as on a hosted runner's container, #870). Per thread, except the throttle and the
//! write fault (process-wide: a napi commit runs on a libuv pool thread its test cannot reach)
//! and the final-path refusal `DENY_FINAL_PATH_ENV` sets for a whole process (a worker in a
//! real container, which its test cannot reach otherwise). Without the feature every hook is
//! inert.

/// Which final-path queries (`GetFinalPathNameByHandleW`) a test refuses with
/// `ERROR_ACCESS_DENIED` (Windows, #870).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(not(feature = "test-hooks"), allow(dead_code))]
pub enum DenyFinalPath {
    /// None.
    #[default]
    Nothing,
    /// The normalised name with the DOS volume name, as GitHub's Windows runner first showed.
    Normalized,
    /// Every query that names the volume through the mount manager (the DOS and GUID volume
    /// names), normalised or as opened, as the runner's container showed next.
    DosVolume,
    /// Every query but the NT volume name as opened, the fallback's last step.
    AllButOpenedNt,
    /// Every query.
    All,
}

/// The environment variable that refuses final-path queries in a whole process when the
/// feature is on: `normalized`, `dos` or `all` ([`DenyFinalPath`]); a test sets it for a
/// worker it spawns into a real AppContainer.
#[cfg(feature = "test-hooks")]
pub const DENY_FINAL_PATH_ENV: &str = "FIN_SHM_TEST_DENY_FINAL_PATH";

#[cfg(feature = "test-hooks")]
mod imp {
    use std::cell::RefCell;
    use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
    use std::time::Duration;

    use super::DenyFinalPath;

    #[derive(Default)]
    struct State {
        maps: u64,
        force_copy: bool,
        force_link: bool,
        no_links: bool,
        before_rename: Option<Box<dyn FnMut()>>,
        after_walk: Option<Box<dyn FnMut()>>,
        after_hold: Option<(usize, Box<dyn FnMut()>)>,
        on_chunk: Option<Box<dyn FnMut(u64)>>,
        full_sync_fault: i32,
        plain_syncs: u64,
        contained: bool,
        deny_final: DenyFinalPath,
        deny_dos_device: bool,
        walk_start: Option<String>,
    }

    thread_local! { static STATE: RefCell<State> = RefCell::default(); }

    /// Bytes a second every copy may move (0: unthrottled), on every thread.
    static THROTTLE: AtomicU64 = AtomicU64::new(0);

    /// The OS error every copy's writes fail with (0: none), on every thread.
    static WRITE_FAULT: AtomicI32 = AtomicI32::new(0);

    /// Every no-replace rename and every hard link fails as on a file system with neither.
    static NO_LINKS: AtomicBool = AtomicBool::new(false);

    /// A cancelled copy leaves its temporary, as a killed process does.
    static ABANDON: AtomicBool = AtomicBool::new(false);

    /// From now on, on every thread, a copy that is cancelled leaves its temporary where it is and
    /// closes its handle, as a process killed mid-copy does (#942 review round 7): a test stops a
    /// copy in its own process as a crash stops one, with no handle left open (Windows refuses
    /// to remove or replace a file another handle holds).
    pub fn abandon_cancelled_copies(on: bool) {
        ABANDON.store(on, Ordering::Relaxed);
    }

    pub(crate) fn abandons_cancelled() -> bool {
        ABANDON.load(Ordering::Relaxed)
    }

    /// From now on, on every thread, a no-replace rename answers `EINVAL` and a hard link
    /// `EPERM`, as on a volume that has neither (some SMB and FAT ones).
    pub fn simulate_no_links(on: bool) {
        NO_LINKS.store(on, Ordering::Relaxed);
    }

    /// [`simulate_no_links`] on this thread only (parallel tests).
    pub fn simulate_no_links_here(on: bool) {
        STATE.with(|s| s.borrow_mut().no_links = on);
    }

    #[cfg_attr(windows, allow(dead_code))]
    pub(crate) fn no_links() -> bool {
        NO_LINKS.load(Ordering::Relaxed) || STATE.with(|s| s.borrow().no_links)
    }

    /// From now on, on this thread, `JobDir::resolve` acts as in an AppContainer that may not
    /// open the job directory's parent (Windows, #870): it opens the job directory itself and
    /// anchors later walks below it there; and a walk on this thread with no anchor on its path
    /// is refused as the container's is (a read then opens the file by its full path).
    pub fn pretend_contained(on: bool) {
        STATE.with(|s| s.borrow_mut().contained = on);
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn pretends_contained() -> bool {
        STATE.with(|s| s.borrow().contained)
    }

    /// From now on, on this thread, a normalised final-path query (`GetFinalPathNameByHandleW`
    /// with `FILE_NAME_NORMALIZED`) fails with `ERROR_ACCESS_DENIED`, as it did for a contained
    /// worker on GitHub's Windows runner while the job directory itself opened (#870).
    pub fn deny_normalized_final_path(on: bool) {
        deny_final_path(if on {
            DenyFinalPath::Normalized
        } else {
            DenyFinalPath::Nothing
        });
    }

    /// From now on, on this thread, the final-path queries `which` names fail with
    /// `ERROR_ACCESS_DENIED` (#870).
    pub fn deny_final_path(which: DenyFinalPath) {
        STATE.with(|s| s.borrow_mut().deny_final = which);
    }

    /// This thread's refusal, else the process's (`DENY_FINAL_PATH_ENV`).
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn final_path_denial() -> DenyFinalPath {
        static ENV: std::sync::OnceLock<DenyFinalPath> = std::sync::OnceLock::new();
        let here = STATE.with(|s| s.borrow().deny_final);
        if here != DenyFinalPath::Nothing {
            return here;
        }
        *ENV.get_or_init(
            || match std::env::var(super::DENY_FINAL_PATH_ENV).as_deref() {
                Ok("normalized") => DenyFinalPath::Normalized,
                Ok("dos") => DenyFinalPath::DosVolume,
                Ok("all") => DenyFinalPath::All,
                _ => DenyFinalPath::Nothing,
            },
        )
    }

    /// From now on, on this thread, the query of the drive letters' devices
    /// (`QueryDosDeviceW`) fails with `ERROR_ACCESS_DENIED` (#870).
    pub fn deny_dos_device_query(on: bool) {
        STATE.with(|s| s.borrow_mut().deny_dos_device = on);
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn denies_dos_device_query() -> bool {
        STATE.with(|s| s.borrow().deny_dos_device)
    }

    /// The first folder the last walk on this thread opened, lower-cased (Windows: the volume
    /// root, or the job-directory anchor, #870).
    pub fn last_walk_start() -> Option<String> {
        STATE.with(|s| s.borrow().walk_start.clone())
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn walk_started(at: &[u16]) {
        let at = String::from_utf16_lossy(at).to_lowercase();
        STATE.with(|s| s.borrow_mut().walk_start = Some(at));
    }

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

    /// Runs `f` once, in the next confined commit on this thread, after its folders were walked
    /// (and held) and before its move: a folder swapped there must not redirect the move.
    pub fn after_confined_walk(f: impl FnMut() + 'static) {
        STATE.with(|s| s.borrow_mut().after_walk = Some(Box::new(f)));
    }

    pub(crate) fn run_after_confined_walk() {
        let f = STATE.with(|s| s.borrow_mut().after_walk.take());
        if let Some(mut f) = f {
            f();
        }
    }

    /// Runs `f` once, in the next confined commit on this thread (Windows), right after its walk
    /// holds the folder at `depth` below the confining root (0: the root) and before it opens or
    /// makes the next one: a mount point set there in place must not redirect what follows.
    pub fn after_confined_hold(depth: usize, f: impl FnMut() + 'static) {
        STATE.with(|s| s.borrow_mut().after_hold = Some((depth, Box::new(f))));
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn run_after_confined_hold(depth: usize) {
        let f = STATE.with(|s| {
            let mut s = s.borrow_mut();
            match &s.after_hold {
                Some((d, _)) if *d == depth => s.after_hold.take(),
                _ => None,
            }
        });
        if let Some((_, mut f)) = f {
            f();
        }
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

    /// Every copy, on every thread, fails its writes with OS error `errno` (0: none): a full
    /// disk is `ENOSPC` (28 on Linux and macOS), Windows' `ERROR_DISK_FULL` 112.
    pub fn fail_copy_writes(errno: i32) {
        WRITE_FAULT.store(errno, Ordering::Relaxed);
    }

    pub(crate) fn write_fault() -> Option<std::io::Error> {
        match WRITE_FAULT.load(Ordering::Relaxed) {
            0 => None,
            e => Some(std::io::Error::from_raw_os_error(e)),
        }
    }

    /// From now on, on this thread, a file sync's `F_FULLFSYNC` (Apple) fails with OS error
    /// `errno` (0: none), as on a volume that refuses it (macOS smbfs: `ENOTSUP`).
    pub fn fail_full_sync(errno: i32) {
        STATE.with(|s| s.borrow_mut().full_sync_fault = errno);
    }

    /// The plain `fsync`s this thread's file syncs fell back to so far (Apple).
    pub fn plain_syncs() -> u64 {
        STATE.with(|s| s.borrow().plain_syncs)
    }

    #[cfg_attr(not(target_vendor = "apple"), allow(dead_code))]
    pub(crate) fn full_sync_fault() -> Option<std::io::Error> {
        match STATE.with(|s| s.borrow().full_sync_fault) {
            0 => None,
            e => Some(std::io::Error::from_raw_os_error(e)),
        }
    }

    #[cfg_attr(not(target_vendor = "apple"), allow(dead_code))]
    pub(crate) fn count_plain_sync() {
        STATE.with(|s| s.borrow_mut().plain_syncs += 1);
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

    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn pretends_contained() -> bool {
        false
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn walk_started(_at: &[u16]) {}

    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn final_path_denial() -> super::DenyFinalPath {
        super::DenyFinalPath::Nothing
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn denies_dos_device_query() -> bool {
        false
    }

    #[cfg_attr(not(target_vendor = "apple"), allow(dead_code))]
    pub(crate) fn full_sync_fault() -> Option<std::io::Error> {
        None
    }

    #[cfg_attr(not(target_vendor = "apple"), allow(dead_code))]
    pub(crate) fn count_plain_sync() {}

    pub(crate) fn copy_forced() -> bool {
        false
    }

    #[cfg_attr(windows, allow(dead_code))]
    pub(crate) fn link_fallback_forced() -> bool {
        false
    }

    pub(crate) fn run_before_rename() {}

    pub(crate) fn run_after_confined_walk() {}

    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn run_after_confined_hold(_depth: usize) {}

    pub(crate) fn copy_chunk(_at: u64) {}

    pub(crate) fn throttle(_bytes: u64) {}

    pub(crate) fn abandons_cancelled() -> bool {
        false
    }

    pub(crate) fn write_fault() -> Option<std::io::Error> {
        None
    }

    #[cfg_attr(windows, allow(dead_code))]
    pub(crate) fn no_links() -> bool {
        false
    }
}

#[cfg(feature = "test-hooks")]
pub use imp::*;
#[cfg(not(feature = "test-hooks"))]
pub(crate) use imp::*;

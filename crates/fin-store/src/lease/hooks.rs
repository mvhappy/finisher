//! Test hooks for the lease (`test-hooks` feature): points where a lease thread can be held,
//! as a share that stalls or a machine that sleeps would hold it, and per-folder faults
//! (reads of `lease.json`, creating it, creating claims).

use std::collections::{HashMap, VecDeque};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::Inner;
use super::clock::lock;

/// Where a hung operation stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HangPoint {
    /// In a heartbeat, after it stamped and verified the record, before it writes.
    BeatBeforeWrite,
    /// In [`super::Lease::check`], before it reads the record.
    CheckBeforeRead,
    /// In [`super::Lease::check`], after it read the record (the record lock released),
    /// before it lists claims.
    CheckAfterVerify,
    /// In [`super::Lease::release`], after its looks, before it looks for the folder again
    /// and writes.
    ReleaseBeforeWrite,
    /// In [`super::Lease::release`], after it looked for the folder again, right before it
    /// writes.
    ReleaseAtWrite,
}

#[derive(Debug, Default)]
pub(super) struct Hang {
    /// Full checks ([`super::Lease::check`]) so far.
    pub(super) full_checks: std::sync::atomic::AtomicU64,
    state: Mutex<(Option<HangPoint>, bool, bool)>,
    cv: Condvar,
}

/// How long the test-side waits allow before failing the test.
const WAIT: Duration = Duration::from_secs(5);

impl Hang {
    /// Blocks here if `point` is armed, until released (the arming is used up).
    pub(super) fn at(&self, point: HangPoint) {
        let mut s = lock(&self.state);
        if s.0 != Some(point) {
            return;
        }
        s.0 = None;
        s.1 = true;
        self.cv.notify_all();
        while !s.2 {
            s = self
                .cv
                .wait(s)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        (s.1, s.2) = (false, false);
    }
}

/// Handle on a lease's hooks; keeps working after the lease is dropped.
#[derive(Clone)]
pub struct LeaseHooks(pub(super) Arc<Inner>);

impl LeaseHooks {
    /// The next operation reaching `point` stops there until [`LeaseHooks::release`].
    pub fn hang(&self, point: HangPoint) {
        let mut s = lock(&self.0.hang.state);
        *s = (Some(point), false, false);
    }

    /// Waits (real time) until an operation is stopped at the armed point.
    pub fn wait_hung(&self) {
        let h = &self.0.hang;
        let s = lock(&h.state);
        let (s, t) =
            h.cv.wait_timeout_while(s, WAIT, |s| !s.1)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        assert!(!t.timed_out() || s.1, "nothing reached the hang point");
    }

    pub fn release(&self) {
        let h = &self.0.hang;
        lock(&h.state).2 = true;
        h.cv.notify_all();
    }

    /// Loses the lease for a reason no fence found (as a heartbeat thread that panicked).
    pub fn lose(&self, reason: &str) {
        self.0
            .set_lost(super::LostKind::Evidence, reason.to_string());
    }

    /// How many full checks (with folder I/O) this lease has done.
    pub fn full_checks(&self) -> u64 {
        self.0
            .hang
            .full_checks
            .load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Whether the heartbeat thread has ended.
    pub fn exited(&self) -> bool {
        *lock(&self.0.exited)
    }

    /// Waits (real time) for the heartbeat thread to end.
    pub fn wait_exited(&self) {
        let until = Instant::now() + WAIT;
        while !self.exited() {
            assert!(Instant::now() < until, "the heartbeat thread did not end");
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

/// What one read of `lease.json` returns ([`fault_record_reads_for_test`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadFault {
    /// The real read.
    Real,
    /// The read fails with this error (as a cifs `soft` mount's `EIO` while it reconnects).
    Error(io::ErrorKind),
    /// The read returns only the first half of the file (a torn or short SMB read).
    Torn,
    /// The read returns the record one heartbeat older (a stale cached read, or a write
    /// that has not landed).
    Stale,
}

#[derive(Debug, Default)]
pub(super) struct Faults {
    pub(super) reads: VecDeque<ReadFault>,
    pub(super) crash_before_publish: bool,
    pub(super) deny_claims: u32,
    pub(super) claim_lands_failing: bool,
    pub(super) no_links: bool,
    /// The next heartbeat writes that land damaged, and whether each also reports an error.
    pub(super) torn_writes: VecDeque<bool>,
    pub(super) crash_after_placeholder: bool,
    pub(super) refuse_rename: bool,
    /// Renames still to fail as busy ([`busy_error`]), and renames attempted so far.
    pub(super) busy_renames: u32,
    pub(super) renames: u32,
    /// Scripted reads of `dir/<branch>.json`, by branch ([`fault_branch_record_reads_for_test`]).
    pub(super) branch_reads: HashMap<String, VecDeque<ReadFault>>,
    /// Reads of a branch record in `dir` attempted so far ([`branch_record_reads_for_test`]).
    pub(super) branch_read_count: u64,
    /// Release writes of a branch record still to fail, by branch
    /// ([`fail_branch_record_writes_for_test`]).
    pub(super) branch_write_fails: HashMap<String, u32>,
}

pub(super) fn faults<T>(dir: &Path, f: impl FnOnce(&mut Faults) -> T) -> T {
    static ALL: OnceLock<Mutex<HashMap<PathBuf, Faults>>> = OnceLock::new();
    let mut all = lock(ALL.get_or_init(Default::default));
    f(all.entry(dir.to_path_buf()).or_default())
}

/// Test hook: of the next reads of `dir/lease.json` (by anyone in this process), `skip` are
/// real, then `n` return `fault`; later ones are real again. Replaces any earlier script.
#[doc(hidden)]
pub fn fault_record_reads_for_test(dir: &Path, skip: usize, fault: ReadFault, n: usize) {
    faults(dir, |f| {
        f.reads = std::iter::repeat_n(ReadFault::Real, skip)
            .chain(std::iter::repeat_n(fault, n))
            .collect();
    });
}

/// Test hook: of the next reads of branch `branch`'s record in `leases/` `dir` (by anyone in this
/// process), `skip` are real, then `n` return `fault` ([`ReadFault::Stale`] reads as real); later
/// ones are real again. Replaces any earlier script for the branch.
#[doc(hidden)]
pub fn fault_branch_record_reads_for_test(
    dir: &Path,
    branch: &str,
    skip: usize,
    fault: ReadFault,
    n: usize,
) {
    faults(dir, |f| {
        let script = std::iter::repeat_n(ReadFault::Real, skip)
            .chain(std::iter::repeat_n(fault, n))
            .collect();
        f.branch_reads.insert(branch.to_string(), script);
    });
}

/// Test hook: the next `n` writes of branch `branch`'s record in `leases/` `dir` by its lease (a
/// release, a mend) fail before touching the file (an SMB write refused); a release's put-back
/// after it is real.
#[doc(hidden)]
pub fn fail_branch_record_writes_for_test(dir: &Path, branch: &str, n: u32) {
    faults(dir, |f| f.branch_write_fails.insert(branch.to_string(), n));
}

/// Whether the release write of `branch`'s record in `dir` about to happen fails
/// ([`fail_branch_record_writes_for_test`]).
pub(super) fn branch_write_fails(dir: &Path, branch: &str) -> bool {
    faults(dir, |f| match f.branch_write_fails.get_mut(branch) {
        Some(n) if *n > 0 => {
            *n -= 1;
            true
        }
        _ => false,
    })
}

/// Test hook: the reads of branch records in `leases/` `dir` attempted so far (each re-read of
/// a torn one counts).
#[doc(hidden)]
pub fn branch_record_reads_for_test(dir: &Path) -> u64 {
    faults(dir, |f| f.branch_read_count)
}

/// Test hook: the next acquisition that creates `dir/lease.json` "crashes" once its record is
/// staged in a temp file, before publishing it: the temp file is left behind, as after a
/// real crash. (Combine with `claim::keep_backed_off_claims_for_test` to leave the claim too.)
#[doc(hidden)]
pub fn crash_before_publishing_record_for_test(dir: &Path) {
    faults(dir, |f| f.crash_before_publish = true);
}

/// Test hook: the next `n` heartbeat writes of `dir/lease.json` land torn (a prefix of the new
/// bytes, up to the first that differs, over the old: a write cut short on the share); with
/// `fails` each also reports an error, else it reports success and only the read-back can tell.
#[doc(hidden)]
pub fn tear_record_writes_for_test(dir: &Path, n: usize, fails: bool) {
    faults(dir, |f| {
        f.torn_writes = std::iter::repeat_n(fails, n).collect()
    });
}

/// Whether the heartbeat write about to happen in `dir` lands torn
/// ([`tear_record_writes_for_test`]), and if so whether it also fails.
pub(super) fn torn_write(dir: &Path) -> Option<bool> {
    faults(dir, |f| f.torn_writes.pop_front())
}

/// Test hook: the next acquisition that creates `dir/lease.json` without hard links "crashes"
/// right after it created the (empty) name, before it moved its record in.
#[doc(hidden)]
pub fn crash_after_placeholder_for_test(dir: &Path) {
    faults(dir, |f| f.crash_after_placeholder = true);
}

/// Test hook: renaming a staged record over an empty `lease.json` in `dir` is refused
/// (`EACCES`, a share that will not rename over a file), so it is written in place.
#[doc(hidden)]
pub fn refuse_rename_for_test(dir: &Path) {
    faults(dir, |f| f.refuse_rename = true);
}

/// Test hook: the next `n` renames over an empty `lease.json` in `dir` fail as busy (as
/// Windows answers while another process holds the file open, [`busy_error`]); later ones go
/// through.
#[doc(hidden)]
pub fn busy_renames_for_test(dir: &Path, n: u32) {
    faults(dir, |f| f.busy_renames = n);
}

/// The error of a busy file: Windows' `ERROR_SHARING_VIOLATION` (32); elsewhere, where no
/// such error exists, `WouldBlock`. Both are transient (`fsio::is_transient`).
pub(super) fn busy_error() -> std::io::Error {
    #[cfg(windows)]
    return std::io::Error::from_raw_os_error(32);
    #[cfg(not(windows))]
    std::io::ErrorKind::WouldBlock.into()
}

/// Test hook: how many renames over an empty `lease.json` in `dir` were attempted.
#[doc(hidden)]
pub fn renames_for_test(dir: &Path) -> u32 {
    faults(dir, |f| f.renames)
}

/// Test hook: publishing a new `lease.json` in `dir` finds no hard links (FAT, macOS smbfs),
/// so it falls back to `create_new` and writing in place.
#[doc(hidden)]
pub fn no_hard_links_for_test(dir: &Path) {
    faults(dir, |f| f.no_links = true);
}

/// Test hook: the next `n` attempts to create a claim in `dir` fail as creating a name that is
/// still pending deletion does on Windows (`ERROR_ACCESS_DENIED`; elsewhere `EBUSY`, which
/// is just as transient). The name is not created.
#[doc(hidden)]
pub fn deny_claim_creates_for_test(dir: &Path, n: u32) {
    faults(dir, |f| f.deny_claims = n);
}

/// Test hook: the next claim created in `dir` lands but reports a transient error (a lost
/// reply, #57), so the retry finds its own claim there.
#[doc(hidden)]
pub fn claim_lands_failing_for_test(dir: &Path) {
    faults(dir, |f| f.claim_lands_failing = true);
}

/// Test hook: another server takes `branch`'s record in `leases/` of `.finisher/` `dot` over,
/// at the next epoch, by an in-place write that bypasses its holder (only a full check sees
/// it). The new holder is a device hash no server has.
#[doc(hidden)]
pub fn take_over_branch_record_for_test(dot: &Path, branch: &str) {
    let path = dot
        .join(super::names::LEASES_DIR)
        .join(super::names::branch_record(branch));
    let mut r = super::record::decode_branch(&std::fs::read(&path).expect("the branch's record"))
        .expect("a v4 record");
    let other = "b".repeat(64);
    (r.server_id, r.holder, r.epoch) = (other.clone(), other, r.epoch + 1);
    crate::fsio::write_in_place(&path, &super::record::encode_branch(&r)).expect("rewritten");
}

/// The error [`deny_claim_creates_for_test`] injects.
pub(super) fn delete_pending() -> io::Error {
    #[cfg(windows)]
    let code = windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED as i32;
    #[cfg(unix)]
    let code = libc::EBUSY;
    #[cfg(not(any(unix, windows)))]
    return io::Error::from(io::ErrorKind::Interrupted);
    #[cfg(any(unix, windows))]
    io::Error::from_raw_os_error(code)
}

//! The walker's descriptor budget (plan 5D Task 4): open directories kept for their
//! children, running reads and reads abandoned past their deadline (which still hold their
//! descriptors) together stay below macOS's default 256.

mod walk_util;

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use fin_library::source::fake::FakeSource;
use fin_library::{DirHandle, RawEntry, RawRel, RootStat, Source, VolumeIdentity, WalkClock};
use walk_util::*;

/// Reads that hang until the walk is over.
const STUCK: usize = 60;
/// The walker hands out at most 64 tasks whose reads have not returned; while the stuck
/// reads run, this many more can.
const FREE: usize = 64 - STUCK;
/// `Timing::entry` of the walk.
const ENTRY: Duration = Duration::from_millis(150);
/// The walk's time once every stuck read has its last progress stamp (0).
const BEFORE: Duration = Duration::from_millis(100);

/// The walk's clock, moved only by the test: whether a read is overdue never depends on how
/// the host scheduled the threads.
#[derive(Debug, Default)]
struct Clock(AtomicU64);

impl WalkClock for Clock {
    fn now(&self) -> Duration {
        Duration::from_nanos(self.0.load(Ordering::SeqCst))
    }
}

impl Clock {
    fn set(&self, t: Duration) {
        self.0.store(t.as_nanos() as u64, Ordering::SeqCst);
    }
}

/// Where the walk is (see the test).
#[derive(Default)]
struct Steps {
    stuck: usize,
    /// Every stuck read is in its listing and the clock reads [`BEFORE`].
    late: bool,
    late_held: usize,
    /// The clock reads [`ENTRY`]: the stuck reads are overdue, no other.
    expired: bool,
    /// The walk returned: the stuck reads end.
    end: bool,
}

/// Counts descriptors as a native source holds them: one per open handle, one more while a
/// listing reads (its fresh offset).
struct Fds {
    inner: FakeSource,
    open: Arc<AtomicUsize>,
    peak: AtomicUsize,
    clock: Arc<Clock>,
    steps: Mutex<Steps>,
    moved: Condvar,
}

struct Guard(Arc<AtomicUsize>);

impl Drop for Guard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

struct Wrapped {
    inner: DirHandle,
    _fd: Guard,
    /// Opened after the clock moved to [`BEFORE`], so every progress stamp of its read is
    /// at least that.
    late: bool,
}

impl Fds {
    fn take(&self) -> Guard {
        let n = self.open.fetch_add(1, Ordering::SeqCst) + 1;
        self.peak.fetch_max(n, Ordering::SeqCst);
        Guard(Arc::clone(&self.open))
    }

    fn wrapped<'a>(&self, dir: &'a DirHandle) -> &'a Wrapped {
        dir.os::<Wrapped>().expect("a wrapped handle")
    }

    fn inner<'a>(&self, dir: &'a DirHandle) -> &'a DirHandle {
        &self.wrapped(dir).inner
    }

    fn steps(&self) -> MutexGuard<'_, Steps> {
        self.steps.lock().unwrap()
    }

    fn wait_until(&self, mut s: MutexGuard<'_, Steps>, done: impl Fn(&Steps) -> bool) {
        while !done(&s) {
            s = self.moved.wait(s).unwrap();
        }
    }

    /// `d000`…`d059`.
    fn is_stuck(rel: &RawRel) -> bool {
        rel.parent().is_some_and(|p| p.is_root())
            && rel
                .name()
                .and_then(|n| {
                    std::str::from_utf8(n.strip_prefix(b"d")?)
                        .ok()?
                        .parse()
                        .ok()
                })
                .is_some_and(|i: usize| i < STUCK)
    }

    /// A stuck read: the last one in moves the clock to [`BEFORE`], with every stuck read's
    /// stamp still 0; each hangs until the walk is over.
    fn hang(&self) {
        let mut s = self.steps();
        s.stuck += 1;
        if s.stuck == STUCK {
            self.clock.set(BEFORE);
            s.late = true;
            self.moved.notify_all();
        }
        self.wait_until(s, |s| s.end);
    }

    /// Any other read below the root. One opened before [`BEFORE`] waits for it. Then the
    /// first [`FREE`] opened after it wait until all of them are in their listings: they hold
    /// every free task, so every earlier read has been answered, and the stuck reads are the
    /// only running ones stamped before [`BEFORE`]. The last one moves the clock to [`ENTRY`],
    /// which makes exactly those overdue; it never moves again.
    fn pace(&self, late: bool) {
        let mut s = self.steps();
        if !late {
            return self.wait_until(s, |s| s.late);
        }
        if s.expired {
            return;
        }
        s.late_held += 1;
        if s.late_held == FREE {
            self.clock.set(ENTRY);
            s.expired = true;
            self.moved.notify_all();
        }
        self.wait_until(s, |s| s.expired);
    }

    fn end(&self) {
        self.steps().end = true;
        self.moved.notify_all();
    }
}

impl Source for Fds {
    fn stat_root(&self) -> std::io::Result<RootStat> {
        self.inner.stat_root()
    }
    fn open_dir(&self, rel: &RawRel) -> std::io::Result<DirHandle> {
        let late = self.steps().late;
        let inner = self.inner.open_dir(rel)?;
        let fd = self.take();
        Ok(DirHandle::new(
            rel.clone(),
            Wrapped {
                inner,
                _fd: fd,
                late,
            },
        ))
    }
    fn read_dir(&self, dir: &DirHandle) -> std::io::Result<Vec<RawEntry>> {
        let _fresh = self.take();
        if Fds::is_stuck(dir.rel()) {
            self.hang();
        } else if !dir.rel().is_root() {
            self.pace(self.wrapped(dir).late);
        }
        self.inner.read_dir(self.inner(dir))
    }
    fn stat_child(&self, parent: &DirHandle, name: &[u8]) -> std::io::Result<Option<RawEntry>> {
        self.inner.stat_child(self.inner(parent), name)
    }
    fn dir_mtime(&self, dir: &DirHandle) -> std::io::Result<Option<i64>> {
        self.inner.dir_mtime(self.inner(dir))
    }
    fn volume(&self, dir: &DirHandle) -> std::io::Result<VolumeIdentity> {
        self.inner.volume(self.inner(dir))
    }
}

#[test]
fn stuck_reads_count_against_the_descriptor_budget() {
    // 200 directories with a subdirectory each (so their handles are kept); the first 60
    // hang past the deadline while the others are read beside them.
    let dirs: Vec<serde_json::Value> = (0..200)
        .map(|i| {
            dir(
                &format!("d{i:03}"),
                i,
                vec![dir("s", 1, vec![file("f", 1)]), file("f", 1)],
            )
        })
        .collect();
    let clock = Arc::new(Clock::default());
    let fds = Arc::new(Fds {
        inner: FakeSource::from_json(&root(dirs).to_string()).unwrap(),
        open: Arc::new(AtomicUsize::new(0)),
        peak: AtomicUsize::new(0),
        clock: Arc::clone(&clock),
        steps: Mutex::default(),
        moved: Condvar::new(),
    });
    let mut o = opts(64);
    o.timing = timing(5_000, ENTRY.as_millis() as u64);
    o.clock = clock;
    let (r, _) = run(Arc::clone(&fds) as Arc<dyn Source>, full(1, None), &o);
    fds.end();
    let s = r.unwrap();
    assert_eq!(s.timeouts, STUCK as u64, "{s:?}");
    let peak = fds.peak.load(Ordering::SeqCst);
    // 64 kept + 64 tasks × 2, the root's handle being one of the tasks'.
    assert!(peak <= 192, "peak {peak} descriptors");
}

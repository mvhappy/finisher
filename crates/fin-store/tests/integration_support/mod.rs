//! Shared helpers for the store integration tests (plan Task 11): several servers (one
//! server-data dir each) on one project folder, all on one [`FakeClock`]. The file server's
//! clock follows the fake clock, so 45 s of lease staleness pass without waiting.
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use fin_core::{CommittedTx, CoreError, Op, Rational, SCHEMA_VERSION, Tx, VideoInfo};
use fin_store::lease::scheduler::Handle;
use fin_store::lease::{FakeClock, LeaseState, MonoClock};
use fin_store::names::SegmentName;
use fin_store::segment::{self, Segment};
use fin_store::{MAIN, OpenOptions, Store, TickReport};
use tempfile::TempDir;

pub mod diverge;
pub mod move_folder;

#[allow(unused_imports)] // Only the targets that move a project folder use it.
pub use move_folder::move_folder;

pub struct Env {
    _tmp: TempDir,
    pub root: PathBuf,
    pub dir: PathBuf,
    pub clock: Arc<FakeClock>,
}

pub fn env() -> Env {
    env_named("My Project")
}

pub fn env_named(name: &str) -> Env {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().to_path_buf();
    let clock = FakeClock::new();
    CLOCK.with(|c| *c.borrow_mut() = Some(clock.clone()));
    Env {
        dir: root.join(name),
        root,
        clock,
        _tmp: tmp,
    }
}

thread_local! {
    /// The clock of this thread's newest [`Env`]: [`try_commit`] waits out the ordering rule
    /// on it.
    static CLOCK: std::cell::RefCell<Option<Arc<FakeClock>>> = const { std::cell::RefCell::new(None) };
}

impl Env {
    pub fn data(&self, server: &str) -> PathBuf {
        self.root.join(format!("server-{server}"))
    }

    pub fn opts(&self) -> OpenOptions {
        OpenOptions {
            clock: Some(self.clock.clone()),
            poll: Some(Duration::from_millis(2)),
            ..OpenOptions::default()
        }
    }

    /// Server `server` creates the project (and holds the lease, epoch 1).
    pub fn create(&self, server: &str) -> Store {
        Store::create_with(
            &self.data(server),
            &self.dir,
            "Demo",
            Rational::from_int(30),
            None,
            self.opts(),
        )
        .unwrap()
    }

    pub fn try_open_at(&self, server: &str, dir: &Path) -> Result<Store, CoreError> {
        Store::open_with(&self.data(server), dir, self.opts()).map_err(CoreError::from)
    }

    pub fn open(&self, server: &str) -> Store {
        self.try_open_at(server, &self.dir).unwrap()
    }

    /// Advances the fake clock by `secs` in 1 s steps, giving heartbeat threads time to beat.
    pub fn advance(&self, secs: u64) {
        for _ in 0..secs {
            self.clock.advance(Duration::from_secs(1));
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Advances the fake clock by `secs` a second at a time, and after each second waits until
    /// every table of `tables` has run step 5 twice (the second poll reads the moved clock; a
    /// table with nothing held, or whose thread ended, is not waited for). Each table so judges
    /// every second on the fake clock, whenever its thread gets the CPU: its beats are on time
    /// (no self-fence), and an idle window starts at the second its activity changed and ends
    /// within the advance. With [`Env::advance`] a thread starved on a loaded host can see an
    /// export late, or never poll past the window, and keep a lease the test expects released
    /// (#990).
    pub fn advance_stepped(&self, tables: &[Arc<Handle>], secs: u64) {
        for _ in 0..secs {
            self.clock.advance(Duration::from_secs(1));
            settle(tables);
        }
    }

    /// [`Env::advance`] for a test whose store `s` must keep its lease across the advance: past
    /// 6 s with no successful beat (one is due every 5 s), it waits up to 5 s of real time for
    /// `s`'s heartbeat thread before moving on. On a loaded host (Windows, a file's tests in
    /// parallel, a coarse timer) the thread can otherwise sleep through the 20 s self-fence while
    /// the fake clock runs on, and the lease is lost (#755). A wait that runs out (the thread
    /// gone, the lease lost) is not repeated: the rest is a plain advance, so the test fails fast.
    /// `main` is bound for the advance (U2 stage 3 Tasks 5–6), so its idle window never runs
    /// out under it: the store is still the holder after it, as before idle release.
    pub fn advance_held(&self, s: &Store, secs: u64) {
        let Some(l) = s.lease() else {
            return self.advance(secs);
        };
        let _bound = bind_main(s);
        let (mut seen, mut since, mut waiting) = (l.heartbeats(), 0, true);
        for _ in 0..secs {
            if waiting && since >= 6 {
                let deadline = Instant::now() + Duration::from_secs(5);
                while l.heartbeats() == seen && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(2));
                }
                waiting = l.heartbeats() != seen;
            }
            self.clock.advance(Duration::from_secs(1));
            std::thread::sleep(Duration::from_millis(5));
            if l.heartbeats() == seen {
                since += 1;
            } else {
                (seen, since) = (l.heartbeats(), 0);
            }
        }
    }

    /// One tick that polls (whatever the cadence), at the fake clock's now.
    pub fn poll(&self, s: &mut Store) -> TickReport {
        s.poll_now_for_test();
        s.tick_report(self.clock.now()).unwrap()
    }

    /// [`Env::poll`], then an attempt at `main`'s lease as a write would make (U2 stage 3
    /// Task 6: leases are acquired on demand, never by a poll): what a poll did before.
    pub fn poll_try(&self, s: &mut Store) -> TickReport {
        let r = self.poll(s);
        s.acquire_for_test(MAIN);
        r
    }

    /// Takes `branch`'s lease as a writer retrying would: an attempt every 2 s (fake), polling
    /// between, until held (at most 120 s). The 2 s are stepped ([`Env::advance_stepped`]) over
    /// `s`'s tables: the leases `s` holds beat, and idle-release when due, on the fake clock
    /// through the wait (#990).
    pub fn take_branch(&self, s: &mut Store, branch: &str) {
        let mut waited = 0;
        while !s.acquire_for_test(branch) {
            assert!(waited <= 120, "not taken: {:?}", s.lease_state_of(branch));
            self.advance_stepped(&tables(&[s]), 2);
            waited += 2;
            self.poll(s);
        }
        // Until U2 stage 3 Task 7 one gate blocks every branch after an acquisition: caught up.
        while s.read_only_for(branch).is_some() {
            assert!(waited <= 120, "not writable: {:?}", s.read_only_for(branch));
            self.advance_stepped(&tables(&[s]), 2);
            waited += 2;
            self.poll(s);
        }
    }

    /// Exports what `s` has pending: a poll starts the 2 s delay, 3 s later a poll writes.
    /// Returns the segments written.
    pub fn flush(&self, s: &mut Store) -> u32 {
        let first = self.poll(s).export.segments_written;
        self.advance(3);
        first + self.poll(s).export.segments_written
    }
}

/// Waits until every table of `tables` has run step 5 twice (the second poll reads the clock as
/// it is now; a table with nothing held, or whose thread ended, is not waited for): whatever is
/// due at the fake clock's now (a beat, an idle release) has run.
pub fn settle(tables: &[Arc<Handle>]) {
    for t in tables {
        t.wait_idle_steps_while_held(2);
    }
}

/// The lease tables of `stores`' leases (one per store and run), each once.
pub fn tables(stores: &[&Store]) -> Vec<Arc<Handle>> {
    let mut out: Vec<Arc<Handle>> = vec![];
    for s in stores {
        for b in s.held_branches_for_test() {
            if let Some(l) = s.lease_of(&b)
                && !out.iter().any(|t| Arc::ptr_eq(t, l.scheduler()))
            {
                out.push(l.scheduler().clone());
            }
        }
    }
    out
}

pub fn asset(path: &str) -> Op {
    fin_core::AssetAdd::media(
        "$a",
        fin_core::AssetLocation::project(path.trim_start_matches('/')),
        Rational::from_int(600),
        Some(VideoInfo {
            width: 1920,
            height: 1080,
            rate: Rational::from_int(30),
            display: None,
            rotation: None,
            pixel_aspect: None,
        }),
        None,
        "fp2:5aef96240bca5582e6fd0468879a26863d81d1c1fb602def55926ef33ec8bb1f",
    )
    .into()
}

pub fn insert(at: i64, asset: &str) -> Op {
    fin_core::ItemInsert {
        id: "$c".into(),
        track: "t1".into(),
        at: Rational::from_int(at),
        duration: Rational::from_int(1),
        mode: fin_core::InsertMode::Ripple,
        body: fin_core::ItemBody::Clip {
            asset: asset.into(),
            source_in: Rational::from_int(0),
            speed: fin_core::Rational::from_int(1),
        },
    }
    .into()
}

/// `item.delete` of `item`, ripple.
pub fn delete_item(item: &str) -> Op {
    Op::from(fin_core::ItemDelete {
        item: item.into(),
        mode: fin_core::DeleteMode::Ripple,
    })
}

/// `item.remove` of `id`, ripple (the inverse of an insert).
pub fn remove_item(id: &str) -> Op {
    Op::from(fin_core::ItemRemove {
        id: id.into(),
        mode: fin_core::DeleteMode::Ripple,
    })
}

/// `item.trim` of `item`'s `edge` by `delta`, ripple.
pub fn trim_item(item: &str, edge: fin_core::Edge, delta: Rational) -> Op {
    Op::from(fin_core::ItemTrim {
        item: item.into(),
        edge,
        delta,
        mode: fin_core::TrimMode::Ripple,
        alone: false,
    })
}

/// A commit to `main`. One refused `CATCHING_UP` by the ordering rule after the lease this
/// commit acquired (U2 stage 3 Task 6: leases are acquired on demand; the 10 s directory-cache
/// wait when another server wrote the branch before) is retried once the wait is over, on the
/// clock of this thread's [`Env`], as a client retries. `CATCHING_UP` for a differing seed
/// (#578) is not retried. [`try_commit_once`] retries nothing.
pub fn try_commit(s: &mut Store, id: &str, ops: Vec<Op>) -> Result<CommittedTx, CoreError> {
    match try_commit_once(s, id, ops.clone()) {
        Err(e) if waits_out(&e) => {
            catch_up(s);
            try_commit_once(s, id, ops)
        }
        r => r,
    }
}

/// Whether `e` is the ordering rule's `CATCHING_UP` after an acquisition (not #578's seed).
pub fn waits_out(e: &CoreError) -> bool {
    e.code == "PROJECT_READ_ONLY"
        && e.details["reason"] == "CATCHING_UP"
        && e.details.get("seedBranch").is_none()
}

/// Waits out the ordering rule's directory-cache wait on this thread's [`Env`] clock (11 s,
/// a second at a time), then polls `s`, so the block after its acquisition lifts.
pub fn catch_up(s: &mut Store) {
    let clock = CLOCK
        .with(|c| c.borrow().clone())
        .expect("an Env on this thread");
    let held = tables(&[&*s]);
    for _ in 0..11 {
        clock.advance(Duration::from_secs(1));
        settle(&held);
    }
    s.poll_now_for_test();
    s.tick_report(clock.now()).unwrap();
}

/// `w` until it is not refused for a lease (U2 stage 3 Task 6: a write acquires its branch's
/// lease on demand): `CATCHING_UP` after the acquisition is waited out ([`catch_up`]), and a
/// branch held elsewhere is tried again every 11 s (fake) until its holder's lease is stale
/// (at most 120 s).
pub fn write_retrying<T>(
    s: &mut Store,
    mut w: impl FnMut(&mut Store) -> Result<T, CoreError>,
) -> T {
    for _ in 0..12 {
        match w(s) {
            Err(e) if waits_out(&e) || e.details["reason"] == "LEASE_HELD" => catch_up(s),
            r => return r.unwrap(),
        }
    }
    w(s).unwrap()
}

/// [`try_commit`] with no retry.
pub fn try_commit_once(s: &mut Store, id: &str, ops: Vec<Op>) -> Result<CommittedTx, CoreError> {
    s.commit(Tx {
        tx_id: id.into(),
        author: "test".into(),
        branch: MAIN.into(),
        base_rev: s.head(MAIN),
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops,
    })
    .map_err(CoreError::from)
}

pub fn commit(s: &mut Store, id: &str, ops: Vec<Op>) -> CommittedTx {
    try_commit(s, id, ops).unwrap()
}

/// The `details.reason` of a refused commit.
pub fn refused(s: &mut Store, id: &str) -> String {
    let e = try_commit_once(s, id, vec![asset("/m/refused.mov")]).unwrap_err();
    assert_eq!(e.code, "PROJECT_READ_ONLY", "{e:?}");
    assert!(e.fix.is_some());
    e.details["reason"].as_str().unwrap().to_string()
}

/// A session bound to `s`'s `main` while the guard lives: its lease is never idle-released
/// (U2 stage 3 Task 5; a test that keeps a store idle past the window while it must stay the
/// holder binds it). `s` holds `main`.
pub fn bind_main(s: &Store) -> fin_store::lease::activity::Binding {
    use fin_store::lease::authority::HeldLease;
    HeldLease::activity(s.lease().expect("holding main"))
        .expect("a branch lease")
        .bind()
}

pub fn held_epoch(s: &Store) -> Option<u64> {
    match s.lease_state() {
        LeaseState::Held { epoch } => Some(epoch),
        _ => None,
    }
}

pub fn seg_dir(dir: &Path) -> PathBuf {
    dir.join(".finisher").join("segments").join(MAIN)
}

/// The canonical segment files on `main`, by first seq.
pub fn segments(dir: &Path) -> Vec<(PathBuf, SegmentName, Segment)> {
    let mut out: Vec<_> = fs::read_dir(seg_dir(dir))
        .map(|rd| {
            rd.filter_map(|e| {
                let p = e.ok()?.path();
                let name = SegmentName::parse(p.file_name()?.to_str()?)?;
                let seg = segment::decode(&fs::read(&p).ok()?).ok()?;
                Some((p, name, seg))
            })
            .collect()
        })
        .unwrap_or_default();
    out.sort_by_key(|(_, n, _)| n.first_seq());
    out
}

/// The txIds of every record in the folder's segments, in seq order.
pub fn folder_tx_ids(dir: &Path) -> Vec<String> {
    segments(dir)
        .iter()
        .flat_map(|(_, _, s)| s.records.clone())
        .map(|r| {
            let v: serde_json::Value = serde_json::from_slice(&r).unwrap();
            v["txId"].as_str().unwrap().to_string()
        })
        .collect()
}

/// Copies `from` to `to` recursively.
pub fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let target = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &target);
        } else {
            fs::copy(e.path(), target).unwrap();
        }
    }
}

/// Runs `f(k, &items[k])` for every item on up to 8 threads. For the arrival-order tests, whose
/// cases are independent (a folder copy and a server of their own each) and CPU-bound. Every
/// item runs; a panic fails the call once all have finished (its message prints as usual).
pub fn par_each<T: Sync>(items: &[T], f: impl Fn(usize, &T) + Sync) {
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .clamp(1, 8)
        .min(items.len());
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = items.get(k) else { break };
                    f(k, item);
                }
            });
        }
    });
}

/// Edits `finisher.project.json` in `dir`.
pub fn edit_project_file(
    dir: &Path,
    f: impl FnOnce(&mut serde_json::Map<String, serde_json::Value>),
) {
    let path = dir.join("finisher.project.json");
    let mut v: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    f(v.as_object_mut().unwrap());
    fs::write(&path, serde_json::to_vec_pretty(&v).unwrap()).unwrap();
}

/// Copies `from` to `to` recursively with hard links, as `cp -al`, rsnapshot or
/// `rsync --link-dest` do: new directories, the same files.
pub fn link_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let target = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            link_dir(&e.path(), &target);
        } else {
            fs::hard_link(e.path(), target).unwrap();
        }
    }
}

/// The scrubbed 4A fixture (`tests/fixtures/4a`), laid out in `tmp`: returns
/// `(server_data, folder)` with the folder copied and `project.fdb` placed at
/// `<server_data>/projects/<id>/project.fdb`. The fixture's recorded folder is gone, so open it
/// with `OpenOptions { relocate: true, .. }`.
pub fn fixture_4a(tmp: &Path) -> (PathBuf, PathBuf) {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/4a");
    let folder = tmp.join("folder");
    copy_dir(&src.join("folder"), &folder);
    let v: serde_json::Value =
        serde_json::from_slice(&fs::read(folder.join("finisher.project.json")).unwrap()).unwrap();
    let server_data = tmp.join("server-data");
    let db = fin_store::db_path(&server_data, v["id"].as_str().unwrap());
    fs::create_dir_all(db.parent().unwrap()).unwrap();
    fs::copy(src.join("project.fdb"), &db).unwrap();
    (server_data, folder)
}

/// The scrubbed 4B fixture (`tests/fixtures/4b`), laid out in `tmp`: returns
/// `(server_data, folder)` with the folder copied and `project.fdb` placed at
/// `<server_data>/projects/<id>/project.fdb`. The fixture's recorded folder is gone, so open it
/// with `OpenOptions { relocate: true, .. }`.
pub fn fixture_4b(tmp: &Path) -> (PathBuf, PathBuf) {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/4b");
    let folder = tmp.join("folder");
    copy_dir(&src.join("folder"), &folder);
    let v: serde_json::Value =
        serde_json::from_slice(&fs::read(folder.join("finisher.project.json")).unwrap()).unwrap();
    let server_data = tmp.join("server-data");
    let db = fin_store::db_path(&server_data, v["id"].as_str().unwrap());
    fs::create_dir_all(db.parent().unwrap()).unwrap();
    fs::copy(src.join("project.fdb"), &db).unwrap();
    (server_data, folder)
}

/// The scrubbed 4C fixture (`tests/fixtures/4c`, plan 5E Task 2), laid out as
/// [`fixture_4b`]: open it with `OpenOptions { relocate: true, .. }`.
pub fn fixture_4c(tmp: &Path) -> (PathBuf, PathBuf) {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/4c");
    let folder = tmp.join("folder");
    copy_dir(&src.join("folder"), &folder);
    let v: serde_json::Value =
        serde_json::from_slice(&fs::read(folder.join("finisher.project.json")).unwrap()).unwrap();
    let server_data = tmp.join("server-data");
    let db = fin_store::db_path(&server_data, v["id"].as_str().unwrap());
    fs::create_dir_all(db.parent().unwrap()).unwrap();
    fs::copy(src.join("project.fdb"), &db).unwrap();
    (server_data, folder)
}

/// The tag `s` mints under (spec 4 §4.9.1): its current namespace, or the one its first claim
/// would take in a folder where no other device claimed.
pub fn tag(s: &Store) -> String {
    s.namespace().map_or_else(
        || fin_core::ids::device_tag(s.project_id(), s.server_id(), 0),
        |(_, t)| t,
    )
}

/// `id` as `s` mints it: `a1` → `a1_<tag>`. Genesis ids (`t1`, `t2`, `tl1`) stay bare, so
/// pass only ids the store allocates.
pub fn tg(s: &Store, id: &str) -> String {
    format!("{id}_{}", tag(s))
}

/// Spec 4 §4.9.1: no `MemIds` id reaches a committed record. Every id a record of `s` binds,
/// names in its intent, resolved or inverse ops, or as its branch, is a placeholder, a
/// genesis id (`t1`, `t2`, `tl1`), `main`, or tagged. Quarantined records included. The
/// first offender, as `txId: id`.
pub fn bare_minted_id(s: &Store) -> Option<String> {
    let conn = rusqlite::Connection::open(s.db_path()).unwrap();
    let mut rows: Vec<Vec<u8>> = vec![];
    for sql in [
        "SELECT record_bytes FROM txs",
        "SELECT record_bytes FROM quarantine",
    ] {
        let mut st = conn.prepare(sql).unwrap();
        rows.extend(st.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap));
    }
    let is_id = |id: &str| {
        fin_core::ID_KINDS
            .iter()
            .any(|k| fin_core::ids::parse_id(id, k.prefix()).is_some())
    };
    let ok = |id: &str| {
        id.starts_with('$')
            || ["t1", "t2", "tl1", MAIN].contains(&id)
            || fin_core::ids::tag_of(id).is_some()
            || !is_id(id)
    };
    for bytes in rows {
        let Ok(v) = serde_json::from_slice(&bytes) else {
            continue;
        };
        let Ok(r) = fin_core::upcast_record(v) else {
            continue;
        };
        let mut ids: Vec<&str> = r.bindings.values().map(String::as_str).collect();
        for op in r.intent.ops.iter().chain(&r.resolved).chain(&r.inverse) {
            ids.extend(op.ids());
        }
        ids.extend(r.branch_id.as_deref());
        if let Some(bad) = ids.into_iter().find(|id| !ok(id)) {
            return Some(format!("{}: {bad}", r.tx_id));
        }
    }
    None
}

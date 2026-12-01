//! U2 stage 3 Task 3: the beat and the scheduler thread per open project (spec 4 §4.9.3 "The
//! holder: one scheduler thread per open project", "The OS lock", "Liveness"; §4.9.6 "one
//! scheduler thread for N held leases", "the restart shortcut per branch", "`SERVER_ID_SHARED`
//! from a beat with a foreign run"; §4.9.1/§4.9.2 the copy-class renewal before the shortcut).
//!
//! Leases are taken through the folder authority (not the store, which keeps its project lease
//! until Task 5a), on a temp folder with a [`FakeClock`]: the monotonic clock moves only when a
//! test advances it, and the beat thread (polling every 2 ms of real time) beats once the fake
//! clock reaches its next beat. Tests wait for a beat attempt through a test hook
//! (`Handle::wait_attempts`), never by sleeping, except for the few that show nothing happens.
//! Another process of the same server data is an authority with another run (`with_run`).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use fin_store::lease::authority::{
    FolderLeaseAuthority, HeldLease, Holder, LeaseAuthority, LeaseScope,
};
use fin_store::lease::beat::{self, Beat};
use fin_store::lease::branch::BranchLease;
use fin_store::lease::record::{self, BranchRecord};
use fin_store::lease::scheduler::{Handle, beat_threads_for_test};
use fin_store::lease::{BeatLock, FakeClock, LeaseState, Params, ServerClock, names};
use fin_store::storage_kind::StorageKind;
use fin_store::{ServerIdentity, server_identity};
use tempfile::TempDir;

const PROJECT: &str = "01jprojectprojectprojectpr";
const OTHER: &str = "01jserverbserverbserverbbb";
const RUN_A: &str = "01jrunarunarunarunarunaaaa";
const RUN_B: &str = "01jrunbrunbrunbrunbrunbbbb";
const RUN_C: &str = "01jruncruncruncruncruncccc";
const RUN_OLD: &str = "01jrunoldrunoldrunoldrunol";

fn s(n: u64) -> Duration {
    Duration::from_secs(n)
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn hash(server: &str) -> String {
    names::own_id(PROJECT, server)
}

/// A project folder (its `.finisher/` with `leases/`) and room for server data beside it.
struct Env {
    _tmp: TempDir,
    root: PathBuf,
    dot: PathBuf,
}

fn env() -> Env {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().to_path_buf();
    let dot = root.join("P").join(".finisher");
    fs::create_dir_all(dot.join(names::LEASES_DIR)).unwrap();
    Env {
        _tmp: tmp,
        root,
        dot,
    }
}

impl Env {
    /// Server data `name`, with its project directory (where `beat.lock` lives).
    fn data(&self, name: &str) -> PathBuf {
        let d = self.root.join(format!("server-{name}"));
        fs::create_dir_all(project_dir(&d)).unwrap();
        d
    }

    fn leases(&self) -> PathBuf {
        self.dot.join(names::LEASES_DIR)
    }
}

fn project_dir(data: &Path) -> PathBuf {
    data.join("projects").join(PROJECT)
}

fn params(kind: StorageKind, c: &Arc<FakeClock>) -> Params {
    Params {
        clock: c.clone(),
        poll: ms(2),
        // Not about idle release (`lease_idle`): its leases never idle out here.
        idle_after: Duration::from_secs(1 << 40),
        ..Params::for_kind(kind)
    }
}

fn local(c: &Arc<FakeClock>) -> Params {
    params(StorageKind::Local, c)
}

/// The authority of server data `data` (identity `id`) on `dot`, as process run `run`.
fn authority(
    dot: &Path,
    c: &Arc<FakeClock>,
    run: &str,
    lock: Option<BeatLock>,
) -> FolderLeaseAuthority {
    let a = FolderLeaseAuthority::new(dot, local(c))
        .for_project(PROJECT)
        .with_run(run);
    match lock {
        Some(l) => a.with_beat_lock(l),
        None => a,
    }
}

fn lock_of(data: &Path, id: &ServerIdentity) -> BeatLock {
    BeatLock::after_renewal(data, &project_dir(data), id, true)
}

fn take(a: &FolderLeaseAuthority, server: &str, b: &str) -> Result<Box<dyn HeldLease>, LeaseState> {
    a.contender(&LeaseScope::Branch(b.into()), &Holder::new(server))
        .try_acquire(&mut || Ok(0))
}

fn table(l: &dyn HeldLease) -> Arc<Handle> {
    l.as_any()
        .downcast_ref::<BranchLease>()
        .expect("a branch lease")
        .scheduler()
        .clone()
}

fn read_beat(e: &Env, server: &str) -> Beat {
    let bytes = fs::read(e.leases().join(names::beat(&hash(server)))).unwrap();
    beat::decode(&bytes).expect("a valid beat")
}

fn read_record(e: &Env, b: &str) -> BranchRecord {
    let bytes = fs::read(e.leases().join(names::branch_record(b))).unwrap();
    record::decode_branch(&bytes).expect("a valid v4 record")
}

fn put_record(e: &Env, b: &str, server: &str, run: &str, epoch: u64, stamp: i64) {
    let r = BranchRecord::new(&hash(server), run, epoch, &hash(server), stamp);
    let path = e.leases().join(names::branch_record(b));
    fin_store::fsio::write_in_place_or_create(&path, &record::encode_branch(&r)).unwrap();
}

fn put_beat(leases: &Path, server: &str, run: &str, n: u64, stamp: i64) {
    let path = leases.join(names::beat(&hash(server)));
    let b = Beat::new(&hash(server), run, n, stamp);
    fin_store::fsio::write_in_place_or_create(&path, &beat::encode(&b)).unwrap();
}

fn server_now(dot: &Path, c: &Arc<FakeClock>) -> i64 {
    let mut clock = ServerClock::new(dot, "testprobe", c.clone());
    clock.probe().unwrap().sample.server_ms
}

fn claims(e: &Env, b: &str) -> Vec<u64> {
    let mut v: Vec<u64> = fs::read_dir(e.leases())
        .unwrap()
        .filter_map(|x| names::Claims::Branch(b).parse(x.unwrap().file_name().to_str()?))
        .collect();
    v.sort_unstable();
    v
}

/// Waits (real time) until `f` holds, failing the test after 5 s.
fn eventually(what: &str, f: impl Fn() -> bool) {
    let until = std::time::Instant::now() + s(5);
    while !f() {
        assert!(std::time::Instant::now() < until, "timed out: {what}");
        std::thread::sleep(ms(2));
    }
}

/// Advances `c` by `by` and waits for the table's next beat attempt.
fn beat_after(c: &FakeClock, t: &Handle, by: Duration) -> u64 {
    let n = t.beats() + t.failed_beats();
    c.advance(by);
    let reached = t.wait_attempts(n + 1);
    assert!(reached > n || t.lost().is_some(), "no beat after {by:?}");
    reached
}

// --- one thread per open project -----------------------------------------------------------

#[test]
fn one_beat_thread_per_open_project_whatever_the_number_of_leases() {
    let (e, f) = (env(), env());
    let c = FakeClock::new();
    let a = authority(&e.dot, &c, RUN_A, None);
    let mut held = Vec::new();
    for (n, want) in [(1, 1), (3, 1), (10, 1)] {
        while held.len() < n {
            let b = if held.is_empty() {
                "main".to_string()
            } else {
                format!("br{}", held.len())
            };
            held.push(take(&a, OTHER, &b).unwrap());
        }
        assert_eq!(table(&*held[0]).held(), n);
        assert_eq!(beat_threads_for_test(&e.dot), want, "{n} leases");
    }
    // Every lease is in the one table.
    assert!(
        held.iter()
            .all(|l| Arc::ptr_eq(&table(&**l), &table(&*held[0])))
    );
    // A second open project has its own thread.
    let b = authority(&f.dot, &c, RUN_A, None);
    let other = [
        take(&b, OTHER, "main").unwrap(),
        take(&b, OTHER, "br1").unwrap(),
    ];
    assert_eq!(beat_threads_for_test(&f.dot), 1);
    assert_eq!(beat_threads_for_test(&e.dot), 1);
    // Closing a project (its leases and its authority) ends its thread only.
    drop(held);
    drop(a);
    eventually("the first project's thread ends", || {
        beat_threads_for_test(&e.dot) == 0
    });
    assert_eq!(beat_threads_for_test(&f.dot), 1);
    drop(other);
}

// --- the beat ------------------------------------------------------------------------------

#[test]
fn the_beat_comes_every_5_s_and_every_60_s_on_a_sync_folder() {
    for (kind, every) in [
        (StorageKind::Local, 5),
        (
            StorageKind::Sync(fin_store::conflict_names::Provider::Dropbox),
            60,
        ),
    ] {
        let e = env();
        let c = FakeClock::new();
        let a = FolderLeaseAuthority::new(&e.dot, params(kind, &c))
            .for_project(PROJECT)
            .with_run(RUN_A);
        let l = take(&a, OTHER, "main").unwrap();
        let t = table(&*l);
        // The first beat comes at once, under this run.
        assert_eq!(t.wait_attempts(1), 1);
        let first = read_beat(&e, OTHER);
        assert_eq!((first.run.as_str(), first.beat), (RUN_A, 1));
        assert_eq!(first.server_id, hash(OTHER));
        c.advance(s(every) - ms(100));
        std::thread::sleep(ms(30));
        assert_eq!(t.beats(), 1, "{kind:?}: not before {every} s");
        beat_after(&c, &t, ms(100));
        assert_eq!(t.beats(), 2, "{kind:?}");
        let second = read_beat(&e, OTHER);
        assert_eq!(second.beat, 2);
        assert!(
            second.probe_server_ms - first.probe_server_ms
                >= i64::try_from(every).unwrap() * 1000 - 100,
            "{kind:?}: {first:?} then {second:?}"
        );
        // Beats keep the lease past 2×TTL of its acquisition.
        for _ in 0..(60 / every).max(5) {
            beat_after(&c, &t, s(every));
        }
        assert_eq!(l.quick_check(), Ok(1), "{kind:?}");
        assert_eq!(t.failed_beats(), 0);
    }
}

#[test]
fn a_beat_read_back_under_another_run_is_server_id_shared_and_loses_every_lease() {
    let e = env();
    let c = FakeClock::new();
    let data = e.data("a");
    let id = server_identity(&data).unwrap();
    let a = authority(&e.dot, &c, RUN_A, Some(lock_of(&data, &id)));
    let main = take(&a, id.id(), "main").unwrap();
    let br1 = take(&a, id.id(), "br1").unwrap();
    let t = table(&*main);
    t.wait_attempts(1);
    // A twin (a clone running beside it, same id) beats between our write and read-back.
    let (leases, twin) = (e.leases(), id.id().to_string());
    t.before_next_read_back(move || put_beat(&leases, &twin, RUN_B, 99, 0));
    beat_after(&c, &t, s(5));
    let lost = t.lost().expect("the table is fenced");
    assert!(lost.contains("SERVER_ID_SHARED"), "{lost}");
    for l in [&main, &br1] {
        let err = l.quick_check().unwrap_err();
        assert!(err.reason.contains("SERVER_ID_SHARED"), "{err:?}");
        assert_eq!(err.kind, fin_store::lease::LostKind::Twin);
        assert_eq!(
            l.state().lost_kind(),
            Some(fin_store::lease::LostKind::Twin)
        );
    }
    eventually("the beat thread ends", || {
        beat_threads_for_test(&e.dot) == 0
    });
    // Today's twin state: the id is marked shared, so the next open renews it.
    let next = server_identity(&data).unwrap();
    assert_eq!(next.renewed_reason(), Some("sharedId"));
    assert_ne!(next.id(), id.id());
}

#[test]
fn one_self_fence_deadline_for_every_lease_and_a_stalled_beat_fences_them_all() {
    let e = env();
    let c = FakeClock::new();
    let a = authority(&e.dot, &c, RUN_A, None);
    let held: Vec<_> = ["main", "br1", "br2"]
        .iter()
        .map(|b| take(&a, OTHER, b).unwrap())
        .collect();
    let t = table(&*held[0]);
    t.wait_attempts(1);
    // Beats that pass move the one deadline for all: 30 s on, past 2×TTL, all held.
    for _ in 0..6 {
        beat_after(&c, &t, s(5));
    }
    assert!(held.iter().all(|l| l.quick_check().is_ok()));
    // The beat stalls (every attempt fails) from the beat at 30 s.
    t.fail_beats(u32::MAX);
    for _ in 0..3 {
        beat_after(&c, &t, s(5)); // 35, 40, 45 s
    }
    c.advance(s(4) + ms(900)); // 49.9 s: 19.9 s after the last beat that passed
    assert!(held.iter().all(|l| l.quick_check().is_ok()));
    c.advance(ms(100)); // 50 s
    for l in &held {
        let err = l.quick_check().unwrap_err();
        assert!(err.reason.contains("self-fenced"), "{err:?}");
    }
    assert!(t.lost().is_some());
    eventually("the fenced table's thread ends", || {
        beat_threads_for_test(&e.dot) == 0
    });
    // A beat that finishes later revives nothing, and a new acquisition starts a new table.
    t.fail_beats(0);
    c.advance(s(5));
    assert!(held[0].quick_check().is_err());
    let br3 = take(&a, OTHER, "br3").unwrap();
    assert!(!Arc::ptr_eq(&table(&*br3), &t));
    assert_eq!(br3.quick_check(), Ok(1));
}

// --- beat.lock -----------------------------------------------------------------------------

#[test]
fn beat_lock_one_process_beats_a_second_follows_and_a_new_run_proves_the_first_gone() {
    let e = env();
    let c = FakeClock::new();
    let data = e.data("a");
    let id = server_identity(&data).unwrap();
    let first = authority(&e.dot, &c, RUN_A, Some(lock_of(&data, &id)));
    let main = take(&first, id.id(), "main").unwrap();
    table(&*main).wait_attempts(1);
    assert!(
        project_dir(&data)
            .join(fin_store::lease::BEAT_LOCK)
            .exists()
    );
    // A second process of the same server data does not beat: it follows, writing nothing.
    let second = authority(&e.dot, &c, RUN_B, Some(lock_of(&data, &id)));
    match take(&second, id.id(), "br1") {
        Err(LeaseState::HeldElsewhere { holder, .. }) => {
            assert!(holder.contains("beat.lock"), "{holder}")
        }
        other => panic!("expected to follow, got {:?}", other.map(|l| l.epoch())),
    }
    assert!(claims(&e, "br1").is_empty());
    assert!(!e.leases().join(names::branch_record("br1")).exists());
    assert_eq!(read_beat(&e, id.id()).run, RUN_A);
    // The first process ends (its lease let go, not released): the lock is free.
    drop(main);
    drop(first);
    // Its record under its run, the lock now the second's: re-taken at once, a fresh epoch.
    let main = take(&second, id.id(), "main").unwrap();
    assert_eq!(main.epoch(), 2);
    assert_eq!(read_record(&e, "main").run, RUN_B);
    table(&*main).wait_attempts(1);
    assert_eq!(read_beat(&e, id.id()).run, RUN_B, "the new run beats");
}

// --- the restart shortcut ------------------------------------------------------------------

#[test]
fn the_restart_shortcut_re_takes_a_branch_with_unexported_rows_and_releases_the_others() {
    let e = env();
    let c = FakeClock::new();
    let data = e.data("a");
    let id = server_identity(&data).unwrap();
    let me = id.id().to_string();
    // A previous process of this server data held main and br1 and died a moment ago: its
    // records and its beat are fresh. Another server holds br2.
    let now = server_now(&e.dot, &c);
    put_record(&e, "main", &me, RUN_OLD, 3, now);
    put_record(&e, "br1", &me, RUN_OLD, 5, now);
    put_beat(&e.leases(), &me, RUN_OLD, 40, now);
    put_record(&e, "br2", OTHER, RUN_B, 2, now);
    put_beat(&e.leases(), OTHER, RUN_B, 7, now);
    // Without beat.lock nothing proves the old run gone: judged by its fresh beat, held.
    let bare = authority(&e.dot, &c, RUN_C, None);
    assert!(matches!(
        take(&bare, &me, "main"),
        Err(LeaseState::HeldElsewhere { .. })
    ));
    drop(bare);
    let a = authority(&e.dot, &c, RUN_C, Some(lock_of(&data, &id)));
    let mut asked = Vec::new();
    // Each branch's lease is handed the store's activity of that branch at its re-take.
    let main_activity = fin_store::lease::activity::Activity::new();
    let kept = a.restart_with(
        &Holder::new(me.clone()),
        &mut |b| {
            asked.push(b.to_string());
            b == "main"
        },
        &mut |b| match b {
            "main" => main_activity.clone(),
            _ => fin_store::lease::activity::Activity::new(),
        },
    );
    assert_eq!(
        asked,
        ["br1", "main"],
        "only our own records of another run"
    );
    assert_eq!(kept.len(), 1);
    let (b, main) = &kept[0];
    assert_eq!((b.as_str(), main.epoch()), ("main", 4));
    assert_eq!(main.quick_check(), Ok(4));
    assert_eq!(main.activity(), Some(main_activity));
    let r = read_record(&e, "main");
    assert_eq!((r.run.as_str(), r.epoch, r.released), (RUN_C, 4, false));
    // br1 had nothing unexported: released at open (at its fresh epoch), free for anyone.
    let r = read_record(&e, "br1");
    assert_eq!((r.run.as_str(), r.epoch, r.released), (RUN_C, 6, true));
    assert_eq!((claims(&e, "main"), claims(&e, "br1")), (vec![4], vec![6]));
    // Another server's record is untouched.
    assert_eq!(read_record(&e, "br2").epoch, 2);
    assert!(claims(&e, "br2").is_empty());
}

// --- the shortcut only after the copy-class renewal ----------------------------------------

/// How server data `a` is copied to `to` and renewed when opened there.
#[derive(Debug, Clone, Copy)]
enum Copy {
    /// Copied on this machine: the directory identity differs.
    OtherDirectory,
    /// Copied to another machine: the machine id differs too.
    OtherMachine,
    /// Run beside its source, found as a twin (same directory identity, the id marked shared).
    SharedId,
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for x in fs::read_dir(from).unwrap() {
        let x = x.unwrap();
        let target = to.join(x.file_name());
        if x.file_type().unwrap().is_dir() {
            copy_dir(&x.path(), &target);
        } else {
            fs::copy(x.path(), target).unwrap();
        }
    }
}

/// Copies `from` to `to` as `how` says and opens it: the identity `server_identity` gives.
fn copy_and_open(from: &Path, to: &Path, how: Copy, source: &str) -> ServerIdentity {
    copy_dir(from, to);
    match how {
        Copy::OtherDirectory => {}
        Copy::OtherMachine => fin_store::identity::set_machine_id_for_test(Some("machine-b")),
        Copy::SharedId => fs::write(to.join("server-id.shared"), format!("{source}\n")).unwrap(),
    }
    let id = server_identity(to).unwrap();
    fin_store::identity::set_machine_id_for_test(Some("machine-a"));
    id
}

#[test]
fn the_shortcut_comes_only_after_the_copy_class_renewal() {
    fin_store::identity::set_machine_id_for_test(Some("machine-a"));
    for how in [Copy::OtherDirectory, Copy::OtherMachine, Copy::SharedId] {
        let e = env();
        let c = FakeClock::new();
        // Same directory identity for source and copy, so only the twin marker renews.
        if matches!(how, Copy::SharedId) {
            fin_store::identity::set_dir_identity_for_test(Some("unix:1:2"), None, None);
        }
        let data = e.data("a");
        let source = server_identity(&data).unwrap();
        let a = authority(&e.dot, &c, RUN_A, Some(lock_of(&data, &source)));
        let held = take(&a, source.id(), "main").unwrap();
        let t = table(&*held);
        t.wait_attempts(1);
        // The server data is copied while A runs, and the copy opens: renewed first.
        let copy_data = e.root.join("server-copy");
        let copy = copy_and_open(&data, &copy_data, how, source.id());
        fin_store::identity::set_dir_identity_for_test(None, None, None);
        let want = match how {
            Copy::OtherDirectory => "otherDirectory",
            Copy::OtherMachine => "otherMachine",
            Copy::SharedId => "sharedId",
        };
        assert_eq!(copy.renewed_reason(), Some(want), "{how:?}");
        assert_ne!(copy.id(), source.id());
        // A's record names another device for the copy: judged by A's beat, held, however long.
        let b = authority(&e.dot, &c, RUN_C, Some(lock_of(&copy_data, &copy)));
        for _ in 0..6 {
            assert!(
                matches!(
                    take(&b, copy.id(), "main"),
                    Err(LeaseState::HeldElsewhere { .. })
                ),
                "{how:?}"
            );
            beat_after(&c, &t, s(5));
        }
        assert_eq!(held.check(), Ok(1), "{how:?}: A still holds main");
        assert_eq!(read_record(&e, "main").run, RUN_A);
        drop(b); // the copy's process ends, its beat.lock free
        // The same copy with the renewal skipped (a test hook) keeps the source's id: its
        // record under another run and a free beat.lock (the copy's own) pass for a restart,
        // and the shortcut takes main from the live source. Two holders of main at once.
        let skipped =
            BeatLock::skipping_renewal_for_test(&copy_data, &project_dir(&copy_data), source.id());
        let twin = authority(&e.dot, &c, RUN_B, Some(skipped));
        let stolen = take(&twin, source.id(), "main").expect("the shortcut takes it");
        assert_eq!(stolen.epoch(), 2);
        assert!(
            held.quick_check().is_ok() && stolen.quick_check().is_ok(),
            "{how:?}: the double holder the renewal's order prevents"
        );
        assert!(
            held.check().is_err(),
            "A finds out only at its next full fence"
        );
    }
}

// --- review fixes: beat.lock for the process's life, the let-go release, the id guard ------

const SERVER_C: &str = "01jservercservercservercccc";

#[test]
fn a_fenced_table_keeps_beat_lock_while_its_leases_live_and_its_successor_shares_it() {
    let e = env();
    let c = FakeClock::new();
    let data = e.data("a");
    let id = server_identity(&data).unwrap();
    let p1 = authority(&e.dot, &c, RUN_A, Some(lock_of(&data, &id)));
    let main = take(&p1, id.id(), "main").unwrap();
    let t = table(&*main);
    t.wait_attempts(1);
    // P1's beats fail until its one deadline passes: the table is fenced, its thread ends.
    t.fail_beats(u32::MAX);
    c.advance(s(20));
    assert!(main.quick_check().is_err());
    eventually("the fenced table's thread ends", || {
        beat_threads_for_test(&e.dot) == 0
    });
    // P1 lives on (its lease object too, as an export past its fence would): beat.lock is
    // still P1's, so P2 of the same server data follows instead of re-taking main at once.
    let p2 = authority(&e.dot, &c, RUN_B, Some(lock_of(&data, &id)));
    match take(&p2, id.id(), "main") {
        Err(LeaseState::HeldElsewhere { holder, .. }) => {
            assert!(holder.contains("beat.lock"), "{holder}")
        }
        other => panic!("P2 must follow, got {:?}", other.map(|l| l.epoch())),
    }
    assert_eq!(read_record(&e, "main").run, RUN_A);
    assert_eq!(claims(&e, "main"), vec![1]);
    // P1's next acquisition starts a new table under the same hold, not "another process".
    let br1 = take(&p1, id.id(), "br1").expect("the successor table shares beat.lock");
    let t2 = table(&*br1);
    assert!(!Arc::ptr_eq(&t2, &t));
    t2.wait_attempts(1);
    assert_eq!(br1.quick_check(), Ok(1));
    // P1 ends (every lease, fence and table of it gone): the lock is free, P2 re-takes main.
    drop((main, br1, t, t2, p1));
    eventually("P1's beat thread ends", || {
        beat_threads_for_test(&e.dot) == 0
    });
    let main = take(&p2, id.id(), "main").expect("P1 is gone");
    assert_eq!(main.epoch(), 2);
}

/// #861: a table past its self-fence deadline whose thread has not looked yet (it wakes late,
/// as on a loaded Windows host) is fenced when the next acquisition joins it, and that
/// acquisition starts a successor table: a lease added to the overdue table would be fenced
/// with it at its thread's next look, right after it was taken.
#[test]
fn an_acquisition_never_joins_a_table_past_its_deadline() {
    let e = env();
    let c = FakeClock::new();
    let a = authority(&e.dot, &c, RUN_A, None);
    let main = take(&a, OTHER, "main").unwrap();
    let t = table(&*main);
    t.wait_attempts(1);
    // The next beat parks between its write and its read-back, so the thread looks at no
    // deadline while the clock passes main's.
    let (entered, parked) = std::sync::mpsc::channel();
    let (go, wait) = std::sync::mpsc::channel::<()>();
    t.before_next_read_back(move || {
        let _ = entered.send(());
        let _ = wait.recv();
    });
    c.advance(s(5));
    parked
        .recv_timeout(s(60))
        .expect("the beat reaches its read-back");
    c.advance(s(20));
    assert_eq!(t.lost(), None, "its thread has not looked yet");
    let br1 = take(&a, OTHER, "br1").expect("a fresh acquisition");
    let t2 = table(&*br1);
    assert!(!Arc::ptr_eq(&t2, &t), "a successor table");
    assert_eq!(t.held(), 1, "br1 is not in the overdue table");
    assert!(t.lost().is_some_and(|r| r.contains("self-fenced")));
    go.send(()).unwrap();
    let lost = main.quick_check().unwrap_err();
    assert!(lost.reason.contains("self-fenced"), "{lost:?}");
    t2.wait_attempts(1);
    assert_eq!(br1.quick_check(), Ok(1));
}

#[test]
fn a_lease_dropped_without_release_is_released_once_no_fence_of_it_remains() {
    let e = env();
    let c = FakeClock::new();
    let a = authority(&e.dot, &c, RUN_A, None);
    let main = take(&a, OTHER, "main").unwrap();
    let br1 = take(&a, OTHER, "br1").unwrap();
    let t = table(&*main);
    t.wait_attempts(1);
    // br1 is dropped while an export still holds its fence: the fence refuses at once, but
    // nothing is released under the export (#429); the table keeps beating for br1.
    let fence = br1.fence();
    drop(br1);
    assert!(
        fence.quick_check().is_err(),
        "a let-go lease's fence refuses"
    );
    let b = authority(&e.dot, &c, RUN_B, None);
    for _ in 0..4 {
        beat_after(&c, &t, s(5));
        assert!(
            matches!(
                take(&b, SERVER_C, "br1"),
                Err(LeaseState::HeldElsewhere { .. })
            ),
            "held while the fence lives"
        );
    }
    assert_eq!((t.released(), t.held()), (0, 2));
    assert!(!read_record(&e, "br1").released);
    // The export ends: the beat thread releases br1, and another server takes it at once,
    // while main stays held (the table beats on). Before the fix it stayed held for good.
    drop(fence);
    eventually("the beat releases br1", || t.released() == 1);
    let r = read_record(&e, "br1");
    assert_eq!((r.run.as_str(), r.epoch, r.released), (RUN_A, 1, true));
    assert_eq!(t.held(), 1);
    let theirs = take(&b, SERVER_C, "br1").expect("free after the release");
    assert_eq!(theirs.check(), Ok(2));
    drop(theirs);
    for _ in 0..8 {
        beat_after(&c, &t, s(5));
    }
    assert_eq!(main.quick_check(), Ok(1));
    assert_eq!(t.released(), 1);
}

#[test]
fn a_lease_dropped_on_a_fenced_table_is_not_released() {
    let e = env();
    let c = FakeClock::new();
    let a = authority(&e.dot, &c, RUN_A, None);
    let main = take(&a, OTHER, "main").unwrap();
    let br1 = take(&a, OTHER, "br1").unwrap();
    let t = table(&*main);
    t.wait_attempts(1);
    t.fail_beats(u32::MAX);
    c.advance(s(20));
    assert!(main.quick_check().is_err());
    drop(br1);
    eventually("the fenced table's thread ends", || {
        beat_threads_for_test(&e.dot) == 0
    });
    std::thread::sleep(ms(30));
    assert_eq!(t.released(), 0);
    assert!(
        !read_record(&e, "br1").released,
        "a fenced table writes nothing"
    );
}

#[test]
fn the_restart_shortcut_serves_only_the_id_the_renewal_left() {
    let e = env();
    let c = FakeClock::new();
    let data = e.data("a");
    let id = server_identity(&data).unwrap();
    // A fresh record and beat of another server id under another run: beat.lock (taken for
    // `id`) proves nothing about it, so it is judged by its beat like anyone's.
    let now = server_now(&e.dot, &c);
    put_record(&e, "main", OTHER, RUN_OLD, 3, now);
    put_beat(&e.leases(), OTHER, RUN_OLD, 40, now);
    let a = authority(&e.dot, &c, RUN_C, Some(lock_of(&data, &id)));
    assert!(
        matches!(
            take(&a, OTHER, "main"),
            Err(LeaseState::HeldElsewhere { .. })
        ),
        "no shortcut for a holder other than the lock's id"
    );
    let r = read_record(&e, "main");
    assert_eq!((r.run.as_str(), r.epoch), (RUN_OLD, 3));
    assert!(claims(&e, "main").is_empty());
}

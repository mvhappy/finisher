//! The in-session seed rebuild (#578, spec 4 §3.8): a store that keeps the project open
//! builds the replacement of a database whose seed differs off the store, and swaps it in
//! under its own mutex only while the live database is unchanged since the build began.

use crate::integration_support;
use crate::seam_support;
use crate::seed_support;

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use fin_core::CoreError;
use fin_store::{MAIN, RebuildCancel, SeedRebuildOutcome, Store, StoreEvent};
use integration_support::*;
use seed_support::*;

/// `a` made six commits; a folder snapshot lies about seq 4; `lied` opened seeded from it,
/// found the difference and holds the lease.
fn lied(e: &Env) -> Store {
    lied_with(e, false).0
}

/// [`lied`], optionally with a second branch `side` made on `main`'s head (its id is
/// returned).
fn lied_with(e: &Env, side: bool) -> (Store, Option<String>) {
    let mut a = e.create("a");
    commits(&mut a, 6);
    let side = side.then(|| {
        a.create_branch(fin_store::BranchCreate {
            tx_id: "side-1".into(),
            author: "test".into(),
            name: Some("side".into()),
            from: MAIN.into(),
            at: None,
            dry_run: false,
            args_hash: None,
        })
        .unwrap()
        .branch
        .id
    });
    let id = a.project_id().to_string();
    let hash = tx_hash_at(a.db_path(), MAIN, 4);
    let at = wrong(a.project_at(MAIN, 4).unwrap());
    a.close().unwrap();
    write_snapshot(&e.dir, &id, (MAIN, 4, &hash), &at, "test");
    let mut s = e.open("lied");
    assert_eq!(s.last_rebuild().unwrap().seeded_from_snapshot, Some(4));
    poll_until_held(e, &mut s);
    assert!(seed_differs(&s), "{:?}", s.status().warnings);
    (s, side)
}

fn files_starting(dir: &Path, prefix: &str) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| n.starts_with(prefix))
        .collect();
    v.sort();
    v
}

fn data_dir(s: &Store) -> &Path {
    s.db_path().parent().unwrap()
}

/// One build off the store, then its report back.
fn rebuild_now(s: &mut Store) -> Option<fin_store::RebuildReport> {
    let job = s.take_due_seed_rebuild().expect("due");
    let out = job.run(&RebuildCancel::default());
    s.finish_seed_rebuild(&job, out)
}

#[test]
fn an_open_store_rebuilds_a_differing_seed_and_swaps_it_in() {
    let e = env();
    let mut s = lied(&e);
    let before = s.status().incarnation;
    assert_eq!(refused(&mut s, "early"), "CATCHING_UP");
    assert!(s.seed_rebuild_due());
    let job = s.take_due_seed_rebuild().expect("due");
    let out = job.run(&RebuildCancel::default());
    // A quiet tick while it built changes nothing the swap checks.
    e.poll(&mut s);
    let r = s.finish_seed_rebuild(&job, out).expect("swapped in");
    assert_eq!(r.reason, "seedDiffers");
    assert_eq!(r.seeded_from_snapshot, None, "no snapshot taken");
    assert_eq!(r.salvaged, 0, "{r:?}");
    assert!(!seed_differs(&s), "{:?}", s.status().warnings);
    assert!(!s.seed_rebuild_due());
    assert_eq!(
        s.project_at(MAIN, 4).unwrap().name,
        "Demo",
        "the log's state"
    );
    assert_ne!(s.status().incarnation, before, "a new incarnation");
    assert!(
        s.take_events()
            .iter()
            .any(|ev| matches!(ev, StoreEvent::Rebuilt { .. })),
        "rebuilt event queued"
    );
    assert_eq!(
        files_starting(data_dir(&s), "project.fdb.replaced-").len(),
        1
    );
    assert!(files_starting(data_dir(&s), "project.fdb.rebuild-").is_empty());
    // Writable again once the next tick has read the folder against the new database.
    e.poll(&mut s);
    commit(&mut s, "after", vec![asset("/m/after.mov")]);
    assert_eq!(s.head(MAIN), 7);
}

#[test]
fn a_database_changed_while_it_built_is_not_swapped() {
    let e = env();
    let mut s = lied(&e);
    let job = s.take_due_seed_rebuild().expect("due");
    let out = job.run(&RebuildCancel::default());
    // Another connection commits meanwhile.
    set_meta(&s, "unrelated", Some("x"));
    assert!(s.finish_seed_rebuild(&job, out).is_none());
    assert!(seed_differs(&s));
    assert!(files_starting(data_dir(&s), "project.fdb.rebuild-").is_empty());
    assert!(files_starting(data_dir(&s), "project.fdb.replaced-").is_empty());
    assert!(!s.seed_rebuild_due(), "waits before trying again");
    // `WAIT_CHANGED`: a minute on the lease clock.
    e.advance_held(&s, 61);
    assert!(s.seed_rebuild_due());
    assert!(rebuild_now(&mut s).is_some());
    assert!(!seed_differs(&s));
}

#[test]
fn a_cancelled_build_leaves_nothing_and_is_due_again() {
    let e = env();
    let mut s = lied(&e);
    let job = s.take_due_seed_rebuild().expect("due");
    let cancel = RebuildCancel::default();
    cancel.cancel();
    let out = job.run(&cancel);
    assert!(matches!(out, SeedRebuildOutcome::Cancelled), "{out:?}");
    assert!(s.finish_seed_rebuild(&job, out).is_none());
    assert!(files_starting(data_dir(&s), "project.fdb.rebuild-").is_empty());
    assert!(seed_differs(&s));
    assert!(s.seed_rebuild_due(), "due again at once");
    // A build cancelled once done is dropped as well.
    let job = s.take_due_seed_rebuild().expect("due");
    let out = job.run(&RebuildCancel::default());
    assert!(matches!(out, SeedRebuildOutcome::Built(_)), "{out:?}");
    out.discard();
    assert!(files_starting(data_dir(&s), "project.fdb.rebuild-").is_empty());
}

#[test]
fn a_failed_seed_rebuild_keeps_the_branch_read_only_until_a_manual_rebuild() {
    let e = env();
    let mut s = lied(&e);
    let job = s.take_due_seed_rebuild().expect("due");
    let out = job.run(&RebuildCancel::default());
    fin_store::fail_next_rebuild_swap_for_test();
    assert!(s.finish_seed_rebuild(&job, out).is_none());
    assert_eq!(meta(&s, "seedRebuildFailed").as_deref(), Some("TEST_FAULT"));
    assert!(!s.seed_rebuild_due(), "not tried again");
    // The old database is back in place and serves reads.
    assert_eq!(s.head(MAIN), 6);
    assert_eq!(s.project_at(MAIN, 4).unwrap().name, "Wrong");
    let err: CoreError = try_commit(&mut s, "late", vec![asset("/m/late.mov")]).unwrap_err();
    assert_eq!(err.details["reason"], "CATCHING_UP", "{err:?}");
    assert!(err.fix.unwrap().contains("fin project rebuild"));
    let r = s.rebuild().unwrap();
    assert_eq!(r.seeded_from_snapshot, None);
    assert!(!seed_differs(&s));
    commit(&mut s, "late", vec![asset("/m/late.mov")]);
}

/// A failure of the disk, not of the data: full, or a transient I/O error.
fn transient(n: u32) -> fin_store::StoreError {
    match n {
        0 => fin_store::StoreError::Db(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_FULL),
            None,
        )),
        1 => fin_store::StoreError::Io {
            path: "project.fdb.rebuild-x".into(),
            source: std::io::Error::from(std::io::ErrorKind::StorageFull),
        },
        _ => fin_store::StoreError::Db(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_IOERR_WRITE),
            None,
        )),
    }
}

/// Disk-full and transient I/O failures wait and retry with a growing backoff while the branch
/// stays read-only (#762, owner ruling 2026-11-25 amending #578); nothing is recorded. The
/// waits (7 min of test clock in all) keep the lease: with a plain advance, a heartbeat thread
/// starved on a loaded Windows host slept through the 20 s self-fence (`LEASE_LOST`, #755).
#[test]
fn a_disk_full_or_io_failure_waits_and_retries_with_backoff() {
    let e = env();
    let mut s = lied(&e);
    let mut wait = 60;
    for n in 0..3 {
        let job = s.take_due_seed_rebuild().expect("due");
        assert!(
            s.finish_seed_rebuild(&job, SeedRebuildOutcome::Failed(transient(n)))
                .is_none()
        );
        assert_eq!(meta(&s, "seedRebuildFailed"), None, "try {n}");
        assert_eq!(seed_warning(&s)["rebuild"], "waiting", "try {n}");
        let err: CoreError = try_commit(&mut s, "late", vec![asset("/m/late.mov")]).unwrap_err();
        assert_eq!(err.details["reason"], "CATCHING_UP", "{err:?}");
        // Not before the wait, which doubles each time.
        e.advance_held(&s, wait - 1);
        assert!(!s.seed_rebuild_due(), "try {n}: due before {wait} s");
        e.advance_held(&s, 2);
        assert!(s.seed_rebuild_due(), "try {n}: not due after {wait} s");
        wait *= 2;
    }
    // Then it goes through, and the branch takes writes.
    assert!(rebuild_now(&mut s).is_some());
    commit(&mut s, "late", vec![asset("/m/late.mov")]);
}

/// A failure of the data (here a corrupt read) is no reason to wait: recorded, as before.
#[test]
fn a_deterministic_failure_still_records_seed_rebuild_failed() {
    let e = env();
    let mut s = lied(&e);
    let job = s.take_due_seed_rebuild().expect("due");
    let corrupt = fin_store::StoreError::Db(rusqlite::Error::SqliteFailure(
        rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CORRUPT),
        None,
    ));
    assert!(
        s.finish_seed_rebuild(&job, SeedRebuildOutcome::Failed(corrupt))
            .is_none()
    );
    assert_eq!(meta(&s, "seedRebuildFailed").as_deref(), Some("DB_ERROR"));
    e.advance(61);
    assert!(!s.seed_rebuild_due(), "not tried again");
}

/// A cancel during the build's import pass stops it there: no segment is read after it, and
/// no verify runs (#578 review: a long call must not wait for the rest of the build).
#[test]
fn a_cancel_during_the_import_stops_the_build_there() {
    let e = env();
    let mut a = e.create("a");
    for i in 0..8 {
        commit(
            &mut a,
            &format!("t{i}"),
            vec![asset(&format!("/m/{i}.mov"))],
        );
        e.flush(&mut a);
    }
    let id = a.project_id().to_string();
    let hash = tx_hash_at(a.db_path(), MAIN, 4);
    let at = wrong(a.project_at(MAIN, 4).unwrap());
    a.close().unwrap();
    write_snapshot(&e.dir, &id, (MAIN, 4, &hash), &at, "test");
    let rec = Arc::new(seam_support::Recording::local(&e.dir));
    let mut opts = e.opts();
    opts.backends.folder = Some(rec.clone());
    let mut s = Store::open_with(&e.data("lied"), &e.dir, opts).unwrap();
    poll_until_held(&e, &mut s);
    assert!(seed_differs(&s), "{:?}", s.status().warnings);
    // Read 1: the build's genesis scan; read 10: its import pass's scan (the first reads
    // each of the eight segments once).
    for at in [1, 10] {
        let job = s.take_due_seed_rebuild().expect("due");
        let cancel = Arc::new(RebuildCancel::default());
        let reads = Arc::new(AtomicUsize::new(0));
        let after = Arc::new(Mutex::new(Vec::<String>::new()));
        let (c, n, late) = (cancel.clone(), reads.clone(), after.clone());
        rec.on_read(Some(Box::new(move |key: &str| {
            if !key.contains("segments/") {
                return;
            }
            if c.cancelled() {
                late.lock().unwrap().push(key.to_string());
            } else if n.fetch_add(1, Ordering::SeqCst) == at {
                c.cancel();
            }
        })));
        let out = job.run(&cancel);
        rec.on_read(None);
        assert!(
            matches!(out, SeedRebuildOutcome::Cancelled),
            "{at}: {out:?}"
        );
        assert!(reads.load(Ordering::SeqCst) > at, "{at}: cancelled");
        let late = after.lock().unwrap().clone();
        assert!(
            late.is_empty(),
            "{at}: segments read after the cancel: {late:?}"
        );
        assert!(files_starting(data_dir(&s), "project.fdb.rebuild-").is_empty());
        assert!(s.finish_seed_rebuild(&job, out).is_none());
        assert!(s.seed_rebuild_due());
    }
}

fn seed_warning(s: &Store) -> serde_json::Value {
    s.status()
        .warnings
        .into_iter()
        .find(|w| w.code == "SEED_DIFFERS")
        .expect("warned")
        .details
        .unwrap()
}

/// A dry run rolls back: it changes nothing the swap checks (#578 review).
#[test]
fn a_dry_run_while_it_builds_does_not_discard_the_build() {
    let e = env();
    let mut s = lied(&e);
    let job = s.take_due_seed_rebuild().expect("due");
    let out = job.run(&RebuildCancel::default());
    let planned = s
        .create_branch(fin_store::BranchCreate {
            tx_id: "plan".into(),
            author: "test".into(),
            name: None,
            from: MAIN.into(),
            at: None,
            dry_run: true,
            args_hash: None,
        })
        .unwrap();
    assert!(planned.dry_run);
    assert!(s.finish_seed_rebuild(&job, out).is_some(), "swapped in");
}

/// A write through the store's own connection discards the build; status says it waits and
/// how many builds were discarded (#578 review).
#[test]
fn a_write_through_the_store_discards_the_build_and_status_says_so() {
    let e = env();
    let mut s = lied(&e);
    assert_eq!(seed_warning(&s)["rebuild"], "due");
    let job = s.take_due_seed_rebuild().expect("due");
    let out = job.run(&RebuildCancel::default());
    s.record_rewind_for_test(MAIN, 6).unwrap();
    assert!(s.finish_seed_rebuild(&job, out).is_none());
    let d = seed_warning(&s);
    assert_eq!(d["rebuild"], "waiting", "{d}");
    assert_eq!(d["discarded"], 1, "{d}");
    for k in ["rebuild", "discarded", "readOnly"] {
        assert!(
            fin_core::events::names::DETAIL_KEYS.get(k).is_some(),
            "{k} is not in DETAIL_KEYS"
        );
    }
    e.advance_held(&s, 61);
    assert_eq!(seed_warning(&s)["rebuild"], "due");
    assert!(rebuild_now(&mut s).is_some());
}

/// While disconnected (#762) every branch row of the status is read-only by the project's
/// `DISCONNECTED` reason, answered without the database (precedence: project first).
#[test]
fn a_disconnected_status_lists_every_branch_as_read_only_disconnected() {
    let e = env();
    let (mut s, side) = lied_with(&e, true);
    let side = side.unwrap();
    assert_eq!(s.status().branches.len(), 2);
    let job = s.take_due_seed_rebuild().expect("due");
    let out = job.run(&RebuildCancel::default());
    fin_store::fail_next_rebuild_reconnect_for_test();
    assert!(s.finish_seed_rebuild(&job, out).is_none());
    let rows: Vec<_> = s
        .status()
        .branches
        .into_iter()
        .map(|b| (b.branch, b.read_only.map(|r| (r.reason.code(), r.scope))))
        .collect();
    let disconnected = |id: &str| (id.to_string(), Some(("DISCONNECTED", id.to_string())));
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(rows.contains(&disconnected(MAIN)), "{rows:?}");
    assert!(rows.contains(&disconnected(&side)), "{rows:?}");
    for b in [MAIN, side.as_str()] {
        let r = s.branch_read_only(b).expect("a reason");
        assert_eq!(r.reason.code(), "DISCONNECTED");
        assert_eq!(s.read_only_for(b).map(|r| r.code()), Some("DISCONNECTED"));
    }
}

/// A swap whose reconnect fails (#762) leaves no usable connection: every call is refused,
/// clearly, until the project is opened again (no empty stand-in database that accepts writes).
#[test]
fn a_failed_reconnect_after_a_swap_refuses_every_call() {
    let e = env();
    let mut s = lied(&e);
    let job = s.take_due_seed_rebuild().expect("due");
    let out = job.run(&RebuildCancel::default());
    fin_store::fail_next_rebuild_reconnect_for_test();
    assert!(s.finish_seed_rebuild(&job, out).is_none());
    let err = s.tick(std::time::Instant::now()).unwrap_err();
    assert_eq!(err.code(), "DB_ERROR", "{err}");
    assert!(err.to_string().contains("reopen"), "{err}");
    let err = CoreError::from(err);
    assert_eq!(err.details["reason"], "DISCONNECTED", "{err:?}");
    assert!(s.project_at(MAIN, 4).is_err());
    assert!(try_commit(&mut s, "late", vec![asset("/m/late.mov")]).is_err());
    // Its status says so: read-only, `DISCONNECTED`, not an empty writable project.
    let ro = s.status().read_only.map(|r| (r.reason.code(), r.fix));
    let (reason, fix) = ro.expect("read-only while disconnected");
    assert_eq!(reason, "DISCONNECTED");
    assert!(fix.contains("open it again"), "{fix}");
    // It holds no lock: `fin project rebuild` runs beside it, and the project opens again.
    fin_store::rebuild_project(&e.data("lied"), &e.dir).unwrap();
    drop(s);
    let s = e.open("lied");
    assert_eq!(s.head(MAIN), 6);
}

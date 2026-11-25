//! The in-session seed rebuild (#578, spec 4 §3.8): a store that keeps the project open
//! builds the replacement of a database whose seed differs off the store, and swaps it in
//! under its own mutex only while the live database is unchanged since the build began.

mod integration_support;
mod seed_support;

use std::path::Path;

use fin_core::CoreError;
use fin_store::{MAIN, RebuildCancel, SeedRebuildOutcome, Store, StoreEvent};
use integration_support::*;
use seed_support::*;

/// `a` made six commits; a folder snapshot lies about seq 4; `lied` opened seeded from it,
/// found the difference and holds the lease.
fn lied(e: &Env) -> Store {
    let mut a = e.create("a");
    commits(&mut a, 6);
    let id = a.project_id().to_string();
    let hash = tx_hash_at(a.db_path(), MAIN, 4);
    let at = wrong(a.project_at(MAIN, 4).unwrap());
    a.close().unwrap();
    write_snapshot(&e.dir, &id, (MAIN, 4, &hash), &at, "test");
    let mut s = e.open("lied");
    assert_eq!(s.last_rebuild().unwrap().seeded_from_snapshot, Some(4));
    poll_until_held(e, &mut s);
    assert!(seed_differs(&s), "{:?}", s.status().warnings);
    s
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
    e.advance(61);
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

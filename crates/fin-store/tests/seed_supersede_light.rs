//! The seed supersede (#577) on fin-node's path: light ticks only note compaction due, and
//! one-unit automatic steps (`Store::run_due_compaction_step_phased`) run it. Every check
//! makes progress, and an idle project stops reporting due.

use crate::integration_support;
use crate::seed_support;

use std::time::Duration;

use fin_store::{CompactReport, MAIN, Store};
use integration_support::*;
use seed_support::*;

/// Light polls, each followed by one automatic step while compaction is due, until it is not
/// (at most `max` steps); the steps' reports.
fn drain(e: &Env, s: &mut Store, max: usize) -> Vec<CompactReport> {
    let mut out = vec![];
    for _ in 0..=max {
        light_poll(e, s);
        if !s.due_work().compaction {
            return out;
        }
        out.push(auto_step(s).expect("the step ran"));
    }
    panic!("still due after {max} steps: {out:?}");
}

fn assert_rests(e: &Env, s: &mut Store) {
    for _ in 0..3 {
        light_poll(e, s);
        if s.due_work().compaction {
            let r = auto_step(s);
            panic!("idle, yet due: {r:?}");
        }
    }
}

/// B1: the supersede runs on the light-tick path, and the project then stops reporting due.
#[test]
fn the_light_tick_supersedes_and_then_rests() {
    let e = env();
    let (mut s, _) = rebuilt_after_a_lie_with(&e, 6, 4, true);
    drain(&e, &mut s, 5);
    let all = snapshots(&e.dir, MAIN);
    assert_eq!(all.len(), 2, "{all:?}");
    assert!(
        all.iter().any(|n| n.starts_with("000000000006-")),
        "{all:?}"
    );
    assert_rests(&e, &mut s);
}

/// B1: an idle project whose snapshots match stops reporting due after one check, also once
/// the names are listed again.
#[test]
fn an_idle_project_stops_reporting_due() {
    let e = env();
    let mut a = e.create("a");
    commits(&mut a, 6);
    e.flush(&mut a);
    let id = a.project_id().to_string();
    let hash = tx_hash_at(a.db_path(), MAIN, 4);
    let at = a.project_at(MAIN, 4).unwrap();
    write_snapshot(&e.dir, &id, (MAIN, 4, &hash), &at, "x");
    // Listed again: the new name is checked once.
    e.advance_held(&a, 61);
    assert_eq!(drain(&e, &mut a, 5).len(), 1);
    assert_rests(&e, &mut a);
    e.advance_held(&a, 61);
    assert_rests(&e, &mut a);
    assert_eq!(snapshots(&e.dir, MAIN).len(), 1);
}

/// B1 (since claim sets): phase 1 runs on the light-tick path.
#[test]
fn the_light_tick_runs_phase_1() {
    let e = env();
    let mut a = e.create("a");
    a.set_test_lease(1, true);
    a.set_compaction_grace_for_test(GRACE);
    let n = fin_store::COMPACT_TRIGGER + 1;
    for i in 0..n {
        commit(
            &mut a,
            &format!("t{i}"),
            vec![asset(&format!("/m/{i}.mov"))],
        );
        // Fixed lease: the clock may jump (the export delay grows under churn).
        light_poll(&e, &mut a);
        e.clock.advance(Duration::from_secs(31));
        light_poll(&e, &mut a);
    }
    let steps = drain(&e, &mut a, 5);
    let written: usize = steps.iter().map(|r| r.manifests.len()).sum();
    assert_eq!(written, 1, "{steps:?}");
}

/// B2: a differing snapshot that syncs in later is judged on the light-tick path once the
/// names are listed again.
#[test]
fn a_snapshot_that_syncs_in_later_is_judged_on_the_light_tick() {
    let e = env();
    let mut a = e.create("a");
    commits(&mut a, 6);
    e.flush(&mut a);
    drain(&e, &mut a, 5);
    let id = a.project_id().to_string();
    let hash = tx_hash_at(a.db_path(), MAIN, 4);
    let at = wrong(a.project_at(MAIN, 4).unwrap());
    write_snapshot(&e.dir, &id, (MAIN, 4, &hash), &at, "x");
    e.advance_held(&a, 61);
    drain(&e, &mut a, 5);
    let all = snapshots(&e.dir, MAIN);
    assert_eq!(all.len(), 2, "{all:?}");
    assert!(
        all.iter().any(|n| n.starts_with("000000000006-")),
        "{all:?}"
    );
    assert_rests(&e, &mut a);
}

/// S3: a lease of another epoch checks again (names alone wait for the next listing).
#[test]
fn a_new_lease_epoch_checks_again() {
    let e = env();
    let mut a = e.create("a");
    commits(&mut a, 6);
    e.flush(&mut a);
    a.set_test_lease(1, true);
    drain(&e, &mut a, 5);
    let id = a.project_id().to_string();
    let hash = tx_hash_at(a.db_path(), MAIN, 4);
    let at = wrong(a.project_at(MAIN, 4).unwrap());
    write_snapshot(&e.dir, &id, (MAIN, 4, &hash), &at, "x");
    light_poll(&e, &mut a);
    assert!(!a.due_work().compaction, "names are listed once a minute");
    a.set_test_lease(2, true);
    drain(&e, &mut a, 5);
    assert_eq!(snapshots(&e.dir, MAIN).len(), 2);
}

/// S3: a rebuild (another incarnation) checks again once its seed is compared.
#[test]
fn a_rebuild_checks_again() {
    let e = env();
    let mut a = e.create("a");
    commits(&mut a, 6);
    e.flush(&mut a);
    let id = a.project_id().to_string();
    let hash = tx_hash_at(a.db_path(), MAIN, 6);
    let at = a.project_at(MAIN, 6).unwrap();
    write_snapshot(&e.dir, &id, (MAIN, 6, &hash), &at, "x");
    drain(&e, &mut a, 5);
    assert_rests(&e, &mut a);
    assert_eq!(a.rebuild().unwrap().seeded_from_snapshot, Some(6));
    let mut due = false;
    for _ in 0..10 {
        light_poll(&e, &mut a);
        if a.due_work().compaction {
            due = true;
            break;
        }
    }
    assert!(due, "the rebuilt database is checked again");
    drain(&e, &mut a, 5);
    assert_rests(&e, &mut a);
    assert_eq!(
        snapshots(&e.dir, MAIN).len(),
        1,
        "it matches: nothing written"
    );
}

/// S3: a newer model's snapshot is never judged (nothing written for it) and never seeds
/// this reader.
#[test]
fn a_newer_models_snapshot_is_never_judged() {
    let e = env();
    let mut a = e.create("a");
    commits(&mut a, 6);
    e.flush(&mut a);
    let id = a.project_id().to_string();
    let hash = tx_hash_at(a.db_path(), MAIN, 6);
    let mut newer = wrong(a.project_at(MAIN, 6).unwrap());
    newer.schema_version = fin_core::SCHEMA_VERSION + 1;
    write_snapshot(&e.dir, &id, (MAIN, 6, &hash), &newer, "x");
    drain(&e, &mut a, 5);
    assert_eq!(snapshots(&e.dir, MAIN).len(), 1);
    a.close().unwrap();
    let b = e.open("b");
    assert_eq!(b.last_rebuild().unwrap().seeded_from_snapshot, None);
}

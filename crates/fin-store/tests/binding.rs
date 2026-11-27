//! Session bindings (U2 stage 3 Task 11; spec 4 §4.9.3 "Bound sessions", §4.9.6 "finisherd
//! bindings for sessions"): `Store::bind(branch)` is a guard that keeps the branch's lease from
//! its idle release while it lives (several bindings keep it while any lives, arch D42); it
//! never acquires a lease by itself, and it outlives the lease's re-acquisition (the next
//! write's), so a lease taken while bound is kept too.

mod integration_support;

use std::time::{Duration, Instant};

use fin_core::{CommittedTx, CoreError, Op, SCHEMA_VERSION, Tx};
use fin_store::lease::authority::HeldLease;
use fin_store::lease::{LeaseState, LostKind, names, record};
use fin_store::{BranchCreate, MAIN, Store};
use integration_support::{Env, asset, env};

fn held(s: &Store, branch: &str) -> Option<u64> {
    match s.lease_state_of(branch) {
        LeaseState::Held { epoch } => Some(epoch),
        _ => None,
    }
}

fn idle_released(s: &Store, branch: &str) -> bool {
    matches!(
        s.lease_state_of(branch),
        LeaseState::Lost {
            kind: LostKind::IdleReleased,
            ..
        }
    )
}

fn released_record(e: &Env, branch: &str) -> bool {
    let path = e
        .dir
        .join(".finisher")
        .join(names::LEASES_DIR)
        .join(names::branch_record(branch));
    std::fs::read(path)
        .ok()
        .and_then(|b| record::decode_branch(&b))
        .is_some_and(|r| r.released)
}

/// A commit to `branch`, retried once past the ordering rule's wait (`CATCHING_UP`).
fn on(e: &Env, s: &mut Store, id: &str, branch: &str, ops: Vec<Op>) -> CommittedTx {
    match once(s, id, branch, ops.clone()) {
        Err(err) if err.details["reason"] == "CATCHING_UP" => {
            e.advance(11);
            e.poll(s);
            once(s, id, branch, ops).unwrap()
        }
        r => r.unwrap(),
    }
}

fn once(s: &mut Store, id: &str, branch: &str, ops: Vec<Op>) -> Result<CommittedTx, CoreError> {
    let base = s.head(branch);
    s.commit(Tx {
        tx_id: id.into(),
        author: "test".into(),
        branch: branch.into(),
        base_rev: base,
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

fn branch(s: &mut Store, tx_id: &str, name: &str) -> String {
    s.create_branch(BranchCreate {
        tx_id: tx_id.into(),
        author: "test".into(),
        name: Some(name.into()),
        from: MAIN.into(),
        at: None,
        dry_run: false,
        args_hash: None,
    })
    .unwrap()
    .branch
    .id
}

/// Advances the fake clock `secs` seconds while `s`'s lease of `branch` beats (as
/// `Env::advance_held`, without its binding: a loaded host's beat thread is waited for, so no
/// self-fence ends the lease), then, while its table holds a lease, lets it run two more idle
/// steps (none runs in a table with nothing held).
fn advance_beating(e: &Env, s: &Store, branch: &str, secs: u64) {
    let Some(l) = s.lease_of(branch) else {
        return e.advance(secs);
    };
    let (mut seen, mut since) = (l.heartbeats(), 0);
    for _ in 0..secs {
        if since >= 6 && matches!(l.state(), LeaseState::Held { .. }) {
            let deadline = Instant::now() + Duration::from_secs(5);
            while l.heartbeats() == seen && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        e.clock.advance(Duration::from_secs(1));
        std::thread::sleep(Duration::from_millis(5));
        if l.heartbeats() == seen {
            since += 1;
        } else {
            (seen, since) = (l.heartbeats(), 0);
        }
    }
    if l.scheduler().held() > 0 {
        l.scheduler().wait_idle_steps(2);
    }
}

/// Waits (real time, up to 5 s) for `branch`'s idle release.
fn wait_idle_released(e: &Env, s: &Store, branch: &str) {
    advance_beating(e, s, branch, 40);
    let until = Instant::now() + Duration::from_secs(5);
    while !idle_released(s, branch) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(idle_released(s, branch), "{:?}", s.lease_state_of(branch));
}

/// The store, holding `main` with nothing to export and no write in flight: idle.
fn idle_store(e: &Env) -> Store {
    let mut a = e.create("a");
    on(e, &mut a, "t0", MAIN, vec![asset("/m/0.mov")]);
    e.flush(&mut a);
    a
}

#[test]
fn a_bound_branch_keeps_its_lease_past_the_idle_window() {
    let e = env();
    let mut a = idle_store(&e);
    let epoch = held(&a, MAIN).unwrap();
    let bound = a.bind(MAIN).unwrap();
    advance_beating(&e, &a, MAIN, 45);
    assert_eq!(held(&a, MAIN), Some(epoch), "bound: kept");
    assert!(!released_record(&e, MAIN));
    assert_eq!(a.lease_of(MAIN).unwrap().scheduler().idle_released(), 0);
    // Unbound, its window runs from the binding's end.
    drop(bound);
    wait_idle_released(&e, &a, MAIN);
    assert!(released_record(&e, MAIN));
}

#[test]
fn several_bindings_keep_the_lease_while_any_lives() {
    let e = env();
    let mut a = idle_store(&e);
    let epoch = held(&a, MAIN).unwrap();
    // Two writer sessions on one branch (arch D42).
    let first = a.bind(MAIN).unwrap();
    let second = a.bind(MAIN).unwrap();
    let activity = HeldLease::activity(a.lease().unwrap()).unwrap();
    assert_eq!(activity.bindings(), 2);
    drop(first);
    advance_beating(&e, &a, MAIN, 45);
    assert_eq!(held(&a, MAIN), Some(epoch), "one binding left: kept");
    assert_eq!(activity.bindings(), 1);
    drop(second);
    assert_eq!(activity.bindings(), 0);
    wait_idle_released(&e, &a, MAIN);
}

#[test]
fn a_binding_acquires_nothing_and_keeps_the_lease_the_next_write_takes() {
    let e = env();
    let mut a = idle_store(&e);
    let epoch = held(&a, MAIN).unwrap();
    wait_idle_released(&e, &a, MAIN);
    let (_, attempts) = a.lease_looks_for_test();
    let bound = a.bind(MAIN).unwrap();
    for _ in 0..3 {
        e.advance(10);
        e.poll(&mut a);
    }
    assert!(
        a.held_branches_for_test().is_empty(),
        "a binding alone takes no lease"
    );
    assert_eq!(
        a.lease_looks_for_test().1,
        attempts,
        "no acquisition attempted"
    );
    assert!(idle_released(&a, MAIN));
    assert!(released_record(&e, MAIN));
    // The next write takes it (at the next epoch); the binding, older than this lease, keeps it.
    on(&e, &mut a, "t1", MAIN, vec![asset("/m/1.mov")]);
    assert_eq!(held(&a, MAIN), Some(epoch + 1));
    e.flush(&mut a);
    advance_beating(&e, &a, MAIN, 45);
    assert_eq!(held(&a, MAIN), Some(epoch + 1), "bound: kept");
    drop(bound);
    wait_idle_released(&e, &a, MAIN);
}

#[test]
fn a_binding_names_its_branch_by_name_or_id_and_keeps_only_that_one() {
    let e = env();
    let mut a = idle_store(&e);
    let side = branch(&mut a, "b0", "side");
    on(&e, &mut a, "t1", &side, vec![asset("/m/1.mov")]);
    e.flush(&mut a);
    let by_name = a.bind("side").unwrap();
    let by_id = a.bind(&side).unwrap();
    let activity = HeldLease::activity(a.lease_of(&side).unwrap()).unwrap();
    assert_eq!(activity.bindings(), 2, "a name and an id bind one branch");
    let side_epoch = held(&a, &side).unwrap();
    // `main` is not bound: released after its window; `side` is kept.
    wait_idle_released(&e, &a, MAIN);
    advance_beating(&e, &a, &side, 5);
    assert_eq!(held(&a, &side), Some(side_epoch));
    drop((by_name, by_id));
    wait_idle_released(&e, &a, &side);
}

#[test]
fn binding_an_unknown_branch_is_branch_not_found() {
    let e = env();
    let mut a = idle_store(&e);
    let err = CoreError::from(a.bind("nope").unwrap_err());
    assert_eq!(err.code, "BRANCH_NOT_FOUND", "{err:?}");
}

#[test]
fn a_binding_may_outlive_its_store() {
    let e = env();
    let mut a = idle_store(&e);
    let bound = a.bind(MAIN).unwrap();
    // A garbage-collected session handle may go after its engine closed.
    a.close().unwrap();
    drop(bound);
}

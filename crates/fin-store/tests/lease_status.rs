//! Read-only per branch in the store (U2 stage 3 Task 8; spec 4 §4.9.3 "Read-only becomes per
//! branch", "Refusals", "Status"):
//!
//! - the lease reasons (`LEASE_HELD`, `LEASE_LOST`, `CATCHING_UP`) are a branch's:
//!   `read_only_for(b)` answers `b`'s, and `Store::read_only` (the project's) carries none;
//! - `branches[].readOnly` carries them (scope: the branch itself); `status.readOnly` is the
//!   project's reason alone, and `status.leases` and `status.beat` publish
//!   `Store::lease_states()` (Task 12, the wire change);
//! - `LEASE_HELD` is `PROJECT_READ_ONLY` `{reason, projectId, branch, holder}`, the holder the
//!   device hash its record names;
//! - `Store::lease_states()` lists every branch this server holds or has seen held elsewhere,
//!   with the beat's `{ageServerMs, check}`;
//! - a beat alone sends no status event (ages are not compared); a change of `leases` sends one.
//!
//! Setup ([`two_servers`]): A creates the project and a branch `side`, exports and closes; A
//! opens again and commits to `main`, B opens and commits to `side`. Each then tries the
//! other's branch once and is refused `LEASE_HELD`.

use crate::integration_support;

use std::time::Duration;

use fin_core::{CommittedTx, CoreError, Op, SCHEMA_VERSION, Tx};
use fin_store::lease::LeaseState;
use fin_store::storage_kind::{MountFacts, NfsCache, StorageKind};
use fin_store::{BranchCreate, BranchReadOnly, MAIN, ReadOnlyReason, Store, StoreEvent};
use integration_support::{Env, asset, commit, env, held_epoch};

/// A commit to `branch`; one refused `CATCHING_UP` (the ordering rule's wait after taking a
/// lease another server held) is retried once the wait is over.
fn try_on(e: &Env, s: &mut Store, id: &str, branch: &str) -> Result<CommittedTx, CoreError> {
    match try_once(s, id, branch, vec![asset(&format!("/m/{id}.mov"))]) {
        Err(err) if err.details["reason"] == "CATCHING_UP" => {
            e.advance(11);
            e.poll(s);
            try_once(s, id, branch, vec![asset(&format!("/m/{id}.mov"))])
        }
        r => r,
    }
}

fn try_once(s: &mut Store, id: &str, branch: &str, ops: Vec<Op>) -> Result<CommittedTx, CoreError> {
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

fn new_branch(s: &mut Store, name: &str) -> String {
    s.create_branch(BranchCreate {
        tx_id: format!("mk-{name}"),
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

/// `branches[].readOnly` of `branch` in `s`'s status.
fn branch_ro(s: &Store, branch: &str) -> Option<BranchReadOnly> {
    s.status()
        .branches
        .into_iter()
        .find(|b| b.branch == branch)
        .expect("listed")
        .read_only
}

fn ro(reason: ReadOnlyReason, scope: &str) -> Option<BranchReadOnly> {
    Some(BranchReadOnly {
        reason,
        scope: scope.into(),
    })
}

struct Two {
    /// Keep it bound (`e: _env` at least): a pattern's `..` drops it at the end of the `let`,
    /// and with it the temp dir, which deletes the project folder under the live stores; a
    /// fence pass then reads a held record missing and the lease is lost (#1215).
    e: Env,
    a: Store,
    b: Store,
    side: String,
    /// B's refusal on `main`, A's on `side`.
    refusals: (CoreError, CoreError),
}

/// The module docs' setup.
fn two_servers() -> Two {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    let side = new_branch(&mut a, "side");
    e.flush(&mut a);
    a.close().unwrap();
    let mut a = e.open("a");
    let mut b = e.open("b");
    try_on(&e, &mut b, "b1", &side).unwrap();
    try_on(&e, &mut a, "a1", MAIN).unwrap();
    let on_main = try_on(&e, &mut b, "b2", MAIN).unwrap_err();
    let on_side = try_on(&e, &mut a, "a2", &side).unwrap_err();
    Two {
        e,
        a,
        b,
        side,
        refusals: (on_main, on_side),
    }
}

#[test]
fn lease_held_is_the_branchs_reason_not_the_projects() {
    let Two {
        e: _env,
        a,
        b,
        side,
        ..
    } = two_servers();
    // B: `main` is held by A; `side` is B's.
    assert_eq!(b.read_only(), None, "no project reason");
    assert_eq!(b.read_only_for(MAIN), Some(ReadOnlyReason::LeaseHeld));
    assert_eq!(b.read_only_for(&side), None);
    assert_eq!(branch_ro(&b, MAIN), ro(ReadOnlyReason::LeaseHeld, MAIN));
    assert_eq!(branch_ro(&b, &side), None);
    // A: the other way round.
    assert_eq!(a.read_only(), None, "no project reason");
    assert_eq!(a.read_only_for(&side), Some(ReadOnlyReason::LeaseHeld));
    assert_eq!(a.read_only_for(MAIN), None);
    assert_eq!(branch_ro(&a, &side), ro(ReadOnlyReason::LeaseHeld, &side));
    assert_eq!(branch_ro(&a, MAIN), None);
}

#[test]
fn status_publishes_leases_and_the_beat_and_the_projects_read_only() {
    let Two {
        e: _env,
        a,
        b,
        side,
        ..
    } = two_servers();
    // `status.leases` is `lease_states().leases`, `status.beat` its beat (Task 12, the wire
    // change); `status.readOnly` is the project's reason alone: a lease's is its branch's.
    let sb = b.status();
    assert_eq!(sb.leases, b.lease_states().leases, "{sb:?}");
    assert!(
        matches!(&sb.leases[MAIN], LeaseState::HeldElsewhere { holder, .. } if *holder == a.device_hash_for_test()),
        "{:?}",
        sb.leases
    );
    assert!(
        matches!(sb.leases[&side], LeaseState::Held { .. }),
        "{sb:?}"
    );
    assert_eq!(
        sb.read_only, None,
        "LEASE_HELD is main's, not the project's"
    );
    assert_eq!(branch_ro(&b, MAIN), ro(ReadOnlyReason::LeaseHeld, MAIN));
    assert_eq!(sb.beat.check, None);
    assert!(sb.beat.age_server_ms.is_some(), "B holds `side`: {sb:?}");
    let sa = a.status();
    assert!(matches!(sa.leases[MAIN], LeaseState::Held { .. }), "{sa:?}");
    assert_eq!(sa.read_only, None);
    // On the wire: `leases` by branch id and `beat`; `lease` and `leaseCheck` are gone, and
    // `relays` is left out while no relay is held.
    let json = serde_json::to_value(&sb).unwrap();
    assert_eq!(json["leases"]["main"]["state"], "heldElsewhere", "{json}");
    assert_eq!(json["leases"][side.as_str()]["state"], "held", "{json}");
    assert_eq!(json["beat"]["check"], serde_json::Value::Null, "{json}");
    assert!(json["beat"]["ageServerMs"].is_i64(), "{json}");
    assert_eq!(json["readOnly"], serde_json::Value::Null, "{json}");
    for gone in ["lease", "leaseCheck", "relays"] {
        assert!(json.get(gone).is_none(), "{gone}: {json}");
    }
    let back: fin_store::ProjectStatus = serde_json::from_value(json).unwrap();
    assert_eq!(back, sb, "it reads back");
}

#[test]
fn a_change_of_leases_is_one_status_event() {
    let Two { e, mut a, side, .. } = two_servers();
    let statuses = |r: fin_store::TickReport| -> Vec<fin_store::ProjectStatus> {
        r.events
            .into_iter()
            .filter_map(|x| match x {
                StoreEvent::Status(s) => Some(*s),
                _ => None,
            })
            .collect()
    };
    let _bound = integration_support::bind_main(&a);
    let other = new_branch(&mut a, "other");
    for _ in 0..3 {
        e.flush(&mut a);
    }
    assert!(a.status().leases.contains_key(&other), "held");
    // Letting `other` go takes it out of `leases`: one status event says so, the next poll none.
    a.release_for_test(&other);
    let got = statuses(e.poll(&mut a));
    assert_eq!(got.len(), 1, "{got:?}");
    assert!(!got[0].leases.contains_key(&other), "{:?}", got[0].leases);
    assert!(got[0].leases.contains_key(&side), "still seen held by B");
    assert_eq!(statuses(e.poll(&mut a)), vec![], "nothing changed since");
}

#[test]
fn lease_held_names_the_branch_and_its_holders_device_hash() {
    let Two {
        e: _env,
        a,
        b,
        side,
        refusals: (on_main, on_side),
    } = two_servers();
    for (err, branch, holder, project) in [
        (&on_main, MAIN, a.device_hash_for_test(), b.project_id()),
        (
            &on_side,
            side.as_str(),
            b.device_hash_for_test(),
            a.project_id(),
        ),
    ] {
        assert_eq!(err.code, "PROJECT_READ_ONLY", "{err:?}");
        assert_eq!(
            err.details,
            serde_json::json!({
                "reason": "LEASE_HELD", "projectId": project, "branch": branch, "holder": holder,
            }),
            "{err:?}"
        );
        assert_eq!(holder.len(), 64, "the record's device hash");
    }
}

#[test]
fn lease_lost_is_the_branchs_alone() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    let side = new_branch(&mut a, "side");
    try_on(&e, &mut a, "s1", &side).unwrap();
    e.flush(&mut a);
    // Another server's record replaces ours of `side`: evidence, `side` alone is lost.
    fin_store::lease::take_over_branch_record_for_test(&e.dir.join(".finisher"), &side);
    let mut waited = 0;
    while matches!(a.lease_state_of(&side), LeaseState::Held { .. }) {
        assert!(waited < 30, "not lost: {:?}", a.lease_state_of(&side));
        e.advance_held(&a, 1);
        e.poll(&mut a);
        waited += 1;
    }
    assert_eq!(a.read_only_for(&side), Some(ReadOnlyReason::LeaseLost));
    assert_eq!(branch_ro(&a, &side), ro(ReadOnlyReason::LeaseLost, &side));
    assert_eq!(a.read_only(), None, "no project reason");
    assert_eq!(a.read_only_for(MAIN), None, "main is still held");
    assert_eq!(branch_ro(&a, MAIN), None);
    assert!(held_epoch(&a).is_some());
}

#[test]
fn catching_up_is_the_reason_of_the_branches_the_gate_holds() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t1", vec![asset("/m/a.mov")]);
    e.flush(&mut a);
    let mut b = e.open("b");
    b.set_test_storage_kind(StorageKind::Network);
    b.set_test_mount(MountFacts {
        nfs: Some(NfsCache {
            dir_attr_max: Duration::from_secs(30),
            cto: true,
        }),
        ..MountFacts::default()
    });
    a.close().unwrap();
    e.poll_try(&mut b);
    assert!(held_epoch(&b).is_some());
    // Until Task 7's gate per branch, one gate holds every write after an acquisition: each
    // branch answers `CATCHING_UP`, the project nothing.
    assert_eq!(b.read_only(), None, "no project reason");
    assert_eq!(b.read_only_for(MAIN), Some(ReadOnlyReason::CatchingUp));
    assert_eq!(branch_ro(&b, MAIN), ro(ReadOnlyReason::CatchingUp, MAIN));
    let err = try_once(&mut b, "b1", MAIN, vec![asset("/m/b.mov")]).unwrap_err();
    assert_eq!(err.details["reason"], "CATCHING_UP", "{err:?}");
}

#[test]
fn a_beat_alone_sends_no_status_event() {
    let Two {
        e,
        mut a,
        mut b,
        side,
        ..
    } = two_servers();
    let statuses = |r: fin_store::TickReport| {
        r.events
            .iter()
            .filter(|x| matches!(x, StoreEvent::Status(_)))
            .count()
    };
    let _bound = integration_support::bind_main(&a);
    // B keeps `side` too: its idle release would change `leases` (a status event of its own).
    let _bound_b = b.bind(&side).unwrap();
    // Settled: both exported, each imported the other's segments.
    for _ in 0..3 {
        e.flush(&mut a);
        e.flush(&mut b);
    }
    let mut seen = 0;
    let mut ages = std::collections::BTreeSet::new();
    let tables = integration_support::tables(&[&a, &b]);
    for i in 0..4 {
        // A beats (every 5 s); B tries `main` again (refused), so its view of A's age moves on.
        // Stepped: each beat thread judges every second, so A beats on the second it is due and
        // B's view, 6 s apart, ages differently each round. A plain advance outruns a thread
        // whose 2 ms wait is a timer tick (~15.6 ms on Windows): A then beat at each round's
        // last second, right before B looked, and every age read 0.
        e.advance_stepped(&tables, 6);
        seen += statuses(e.poll(&mut a));
        let err = try_once(&mut b, &format!("r{i}"), MAIN, vec![asset("/m/r.mov")]).unwrap_err();
        assert_eq!(err.details["reason"], "LEASE_HELD", "{err:?}");
        if let LeaseState::HeldElsewhere { age_server_ms, .. } = b.lease_state() {
            ages.insert(age_server_ms);
        }
        seen += statuses(e.poll(&mut b));
    }
    assert!(ages.len() > 1, "the age moved: {ages:?}");
    assert_eq!(seen, 0, "only ages changed");
}

#[test]
fn lease_states_lists_the_branches_held_here_or_seen_held_elsewhere_and_the_beat() {
    let Two {
        e, mut a, b, side, ..
    } = two_servers();
    let other = new_branch(&mut a, "other");
    let sa = a.lease_states();
    assert_eq!(
        sa.leases.keys().cloned().collect::<Vec<_>>(),
        {
            let mut v = vec![MAIN.to_string(), side.clone(), other.clone()];
            v.sort();
            v
        },
        "{sa:?}"
    );
    assert!(matches!(sa.leases[MAIN], LeaseState::Held { .. }), "{sa:?}");
    assert!(
        matches!(sa.leases[&other], LeaseState::Held { .. }),
        "{sa:?}"
    );
    assert!(
        matches!(&sa.leases[&side], LeaseState::HeldElsewhere { holder, .. } if *holder == b.device_hash_for_test()),
        "{sa:?}"
    );
    let sb = b.lease_states();
    assert_eq!(sb.leases.len(), 2, "B never met `other`: {sb:?}");
    assert!(
        matches!(sb.leases[&side], LeaseState::Held { .. }),
        "{sb:?}"
    );
    assert!(
        matches!(&sb.leases[MAIN], LeaseState::HeldElsewhere { holder, .. } if *holder == a.device_hash_for_test()),
        "{sb:?}"
    );
    // The beat: how long ago this server's last beat passed, and the last check's trouble.
    assert!(sa.beat.age_server_ms.is_some_and(|ms| ms >= 0), "{sa:?}");
    assert_eq!(sa.beat.check, None);
    let _bound = integration_support::bind_main(&a);
    e.advance_held(&a, 2);
    let later = a.lease_states();
    assert!(
        later.beat.age_server_ms > sa.beat.age_server_ms,
        "{sa:?} {later:?}"
    );
    assert_eq!(later.without_ages(), sa.without_ages(), "only ages moved");
}

#[test]
fn lease_states_of_a_store_that_holds_nothing_list_main_alone() {
    let e = env();
    let mut a = e.create("a");
    commit(&mut a, "t0", vec![asset("/m/0.mov")]);
    e.flush(&mut a);
    a.close().unwrap();
    let a = e.open("a");
    let s = a.lease_states();
    assert_eq!(s.leases.keys().collect::<Vec<_>>(), vec![MAIN], "{s:?}");
    assert!(!matches!(s.leases[MAIN], LeaseState::Held { .. }), "{s:?}");
    assert_eq!(s.beat.age_server_ms, None, "no beat: nothing held");
}

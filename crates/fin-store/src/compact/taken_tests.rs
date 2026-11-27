//! U2 stage 3 Task 6, round 4 (O1, O2): a compaction run lets go only of a lease nobody used
//! since the run took it.

use fin_core::{Rational, SCHEMA_VERSION, Tx};
use serde_json::json;

use super::taken::{end, let_go};
use crate::{MAIN, Store};

fn store() -> (tempfile::TempDir, Store) {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    let s = Store::create(
        &data,
        &tmp.path().join("p"),
        "Demo",
        Rational::from_int(30),
        None,
    );
    (tmp, s.unwrap())
}

fn commit(s: &mut Store, id: &str) {
    let op = json!({ "op": "marker.add", "id": "$m", "timeline": "tl1", "at": "1", "label": id });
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
        ops: vec![serde_json::from_value(op).unwrap()],
    })
    .unwrap();
}

fn exported(s: &mut Store) {
    let now = s.ctl.now();
    let r = crate::export::export_pending(s, now, true).unwrap();
    assert_eq!(r.error, None);
    assert!(!s.ctl.activity(MAIN).unexported());
}

/// `main` as a run took it: exported, recorded in `taken` with its uses now.
fn taken_by_a_run(s: &mut Store) {
    exported(s);
    assert!(s.holds(MAIN));
    let uses = s.ctl.activity(MAIN).uses();
    s.compact.taken.insert(MAIN.into(), uses);
}

#[test]
fn a_run_that_cannot_run_keeps_a_lease_a_user_wrote_since_it_took_it() {
    let (_tmp, mut s) = store();
    taken_by_a_run(&mut s);
    commit(&mut s, "u1");
    let gate = s.ctl.gate();
    let_go(&mut s, gate);
    assert!(s.holds(MAIN), "unexported rows released");
}

#[test]
fn a_run_ending_keeps_a_lease_a_user_wrote_since_it_took_it() {
    let (_tmp, mut s) = store();
    taken_by_a_run(&mut s);
    // Written and exported: nothing busy any more, but used since the run took it.
    commit(&mut s, "u1");
    exported(&mut s);
    end(&mut s, false);
    assert!(s.holds(MAIN), "released a lease the user wrote");
}

#[test]
fn a_run_lets_go_of_a_lease_nobody_used_since_it_took_it() {
    for cannot_run in [false, true] {
        let (_tmp, mut s) = store();
        taken_by_a_run(&mut s);
        // The gate opening is no use of the branch.
        s.ctl.gate_pending_on(MAIN);
        s.ctl.set_gate(crate::tick::Gate::Open);
        if cannot_run {
            let_go(&mut s, crate::tick::Gate::Open);
        } else {
            end(&mut s, false);
        }
        assert!(!s.holds(MAIN), "cannot_run {cannot_run}: kept");
        assert!(s.compact.taken.is_empty());
    }
}

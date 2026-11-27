//! U2 stage 3 Task 6, round 4 (O1, O2): a compaction run lets go only of a lease nobody used
//! since the run took it.

use fin_core::{Rational, SCHEMA_VERSION, Tx};
use serde_json::json;

use super::CompactFail;
use super::taken::{end, let_go, take};
use crate::tick::{Gate, Pending};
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
    let_go(&mut s, &gate);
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
        let now = s.ctl.now();
        let pending = Pending {
            since: now,
            wait_until: None,
            known: true,
        };
        s.ctl.arm(MAIN, pending);
        s.ctl.open_gate(MAIN);
        if cannot_run {
            let_go(&mut s, &Gate::Open);
        } else {
            end(&mut s, false);
        }
        assert!(!s.holds(MAIN), "cannot_run {cannot_run}: kept");
        assert!(s.compact.taken.is_empty());
    }
}

// Round 6, B-1 (D2): a run that cannot run keeps a lease it took with rows unexported, and
// the ordering rule's block its acquisition armed stays with it until a pass ran.
#[test]
fn a_run_whose_lifting_pass_fails_leaves_the_gate_pending_on_a_lease_it_keeps() {
    let (_tmp, mut s) = store();
    commit(&mut s, "u1");
    // As after a self-fence: `main` not held, its rows unexported.
    s.release_taken_by(&[MAIN.into()], "test", false);
    assert!(!s.holds(MAIN));
    let gate = s.ctl.gate();
    assert_eq!(gate, Gate::Open);
    s.compact.fail_at = Some(CompactFail::RunImportPass);
    assert!(take(&mut s, &[], |_| true, &gate).is_err());
    assert!(s.holds(MAIN), "kept: its rows are unexported");
    assert_ne!(s.ctl.gate(), Gate::Open, "the block went with the run");
    // Nothing is exported before a pass after the acquisition.
    let now = s.ctl.now();
    let r = crate::export::export_pending(&mut s, now, true).unwrap();
    assert_eq!(r.segments_written, 0, "exported before catching up");
    s.import_pass().unwrap();
    assert_eq!(s.ctl.gate(), Gate::Open);
    exported(&mut s);
}

#[test]
fn a_run_that_cannot_run_while_its_wait_runs_leaves_the_gate_pending_on_a_lease_it_keeps() {
    let (_tmp, mut s) = store();
    commit(&mut s, "u1");
    s.release_taken_by(&[MAIN.into()], "test", false);
    let gate = s.ctl.gate();
    // `start`'s acquisitions, a directory-cache wait due (no lifting pass), then a reason it
    // cannot run (`cannot_run`, `main`'s quick check): `let_go`.
    let taken = s.acquire_for_run(&[], |_| true);
    assert_eq!(taken, [MAIN]);
    let uses = s.ctl.activity(MAIN).uses();
    s.compact.taken.insert(MAIN.into(), uses);
    let now = s.ctl.now();
    let pending = Pending {
        since: now,
        wait_until: Some(now + std::time::Duration::from_secs(10)),
        known: true,
    };
    s.ctl.arm(MAIN, pending);
    let_go(&mut s, &gate);
    assert!(s.holds(MAIN), "kept: its rows are unexported");
    assert_eq!(s.ctl.gate_of(MAIN), Some(pending));
}

#[test]
fn a_run_that_cannot_run_restores_the_gate_once_it_let_go_of_all_it_took() {
    let (_tmp, mut s) = store();
    exported(&mut s);
    s.release_taken_by(&[MAIN.into()], "test", false);
    let gate = s.ctl.gate();
    s.compact.fail_at = Some(CompactFail::RunImportPass);
    assert!(take(&mut s, &[], |_| true, &gate).is_err());
    assert!(!s.holds(MAIN));
    assert_eq!(s.ctl.gate(), gate);
}

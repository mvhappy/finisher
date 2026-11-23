//! Properties of pending transactions under random interleavings (#321, arch D50, Task 4), with
//! fin-store as the server, as the 4B `props_*` suites run theirs:
//!
//! - `converges`: own proposals, withdrawals, sends (committed or refused) and foreign commits in
//!   any order; once everything is answered and applied, the queue is empty and the committed
//!   state is the store head's.
//! - `predicts`: for every sent transaction the store commits, the prediction just before its
//!   record equals the record's result (modulo allocated ids); the client and the server measure
//!   alike here, so a prediction never fails where the store commits.
#![cfg(not(target_arch = "wasm32"))]

mod pending_support;

use fin_core::Project;
use fin_wasm::core::session::Session;
use pending_support::*;
use proptest::prelude::*;
use serde_json::Value;

fn config(default: u32) -> proptest::test_runner::Config {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default);
    proptest::test_runner::Config {
        cases,
        failure_persistence: None,
        ..proptest::test_runner::Config::default()
    }
}

/// One edit: an insert at `at` (`dur` long), or a trim (by `by`), split or delete of the
/// `pick`-th item there is.
#[derive(Debug, Clone)]
struct Edit {
    kind: u8,
    at: i64,
    dur: i64,
    pick: usize,
    by: i64,
}

#[derive(Debug, Clone)]
enum Act {
    Propose(Edit),
    Foreign(Edit),
    Send,
    CatchUp(u64),
    Withdraw(usize),
}

fn edit() -> impl Strategy<Value = Edit> {
    (
        0u8..4,
        0i64..16,
        1i64..4,
        0usize..8,
        prop_oneof![Just(-1i64), Just(1), Just(2)],
    )
        .prop_map(|(kind, at, dur, pick, by)| Edit {
            kind,
            at,
            dur,
            pick,
            by,
        })
}

fn act() -> impl Strategy<Value = Act> {
    prop_oneof![
        4 => edit().prop_map(Act::Propose),
        3 => edit().prop_map(Act::Foreign),
        2 => Just(Act::Send),
        2 => (1u64..4).prop_map(Act::CatchUp),
        1 => (0usize..4).prop_map(Act::Withdraw),
    ]
}

/// `(name, duration in whole seconds)` of each item on `t1` of `p`.
fn items(p: &Project) -> Vec<(String, i64)> {
    spans(p, "t1")
        .into_iter()
        .map(|(id, _, d)| (id, d.parse::<f64>().map_or(1, |d| d as i64)))
        .collect()
}

/// The op `e` stands for, naming its item as `name`.
fn edit_op(e: &Edit, asset: &str, name: Value, len: i64) -> Option<Value> {
    let mut v = match e.kind {
        0 => return Some(op(clip(asset, "$n", e.at, e.dur))),
        _ if name.is_null() => return None,
        1 => op(trim("x", e.by)),
        2 if len > 1 => op(split("x", 1, "$r")),
        2 => return None,
        _ => op(delete("x")),
    };
    v["item"] = name;
    Some(v)
}

/// The client's edit: an item of the committed state by id, or a pending one by
/// `{pending, placeholder}`.
fn propose(sess: &mut Session, s: &Server, e: &Edit, n: usize) {
    let mut names: Vec<(Value, i64)> = items(sess.project())
        .into_iter()
        .map(|(id, d)| (Value::String(id), d))
        .collect();
    for row in sess.pending() {
        if let Some(b) = sess.pending_bindings(&row.tx_id) {
            let spec = items(sess.speculative());
            for (ph, id) in b {
                if let Some((_, d)) = spec.iter().find(|(i, _)| i == id) {
                    let name = serde_json::json!({"pending": row.tx_id, "placeholder": ph});
                    names.push((name, *d));
                }
            }
        }
    }
    let (name, len) = if names.is_empty() {
        (Value::Null, 0)
    } else {
        names[e.pick % names.len()].clone()
    };
    if let Some(o) = edit_op(e, &s.id("a1"), name, len) {
        // A refused proposal queues nothing; either is fine here.
        let _ = sess.propose(&proposal(&format!("p{n}"), &[o]));
    }
}

fn foreign(s: &mut Server, e: &Edit, n: usize) {
    let head = items(&s.head());
    let (name, len) = if head.is_empty() {
        (Value::Null, 0)
    } else {
        let (id, d) = head[e.pick % head.len()].clone();
        (Value::String(id), d)
    };
    if let Some(o) = edit_op(e, &s.id("a1"), name, len) {
        let o = serde_json::from_value(o).unwrap();
        let _ = s.try_foreign(&format!("f{n}"), vec![o]);
    }
}

/// Sends the head of the queue when nothing is in flight; a refusal comes back as `reject`.
fn send_head(sess: &mut Session, s: &mut Server) {
    let Some(head) = sess.pending().first().cloned() else {
        return;
    };
    let Ok(form) = sess.mark_sent(&head.tx_id) else {
        return;
    };
    if let Err(e) = s.store.commit(form.tx).map_err(core) {
        sess.reject(&head.tx_id, e).unwrap();
    }
}

/// Applies the server's next `n` records; with `strict`, a sent tx the store committed must
/// have been predicted (the comparison itself is [`catch_up_to`]'s).
fn catch_up_some(sess: &mut Session, s: &Server, n: u64, strict: bool) {
    let to = sess.rev() + n;
    if strict {
        let records = s.store.ops_since(fin_store::MAIN, sess.rev()).unwrap();
        for c in records.iter().filter(|c| c.rev <= to) {
            if let Some(row) = sess.pending().first()
                && row.tx_id == c.tx.tx_id
            {
                assert!(
                    sess.sent_prediction().is_some(),
                    "{}: committed by the store, not predicted ({:?})",
                    row.tx_id,
                    row.state
                );
            }
            catch_up_to(sess, s, c.rev);
        }
    } else {
        catch_up_to(sess, s, to);
    }
}

fn run(acts: &[Act], strict: bool) {
    let mut s = server();
    let mut sess = session(&s);
    for (n, a) in acts.iter().enumerate() {
        match a {
            Act::Propose(e) => propose(&mut sess, &s, e, n),
            Act::Foreign(e) => foreign(&mut s, e, n),
            Act::Send => {
                let in_flight = sess.pending().iter().any(|r| r.state != pending_queued());
                if !in_flight {
                    send_head(&mut sess, &mut s);
                }
            }
            Act::CatchUp(k) => catch_up_some(&mut sess, &s, *k, strict),
            Act::Withdraw(i) => {
                if let Some(r) = sess.pending().get(*i).cloned() {
                    let _ = sess.withdraw(&r.tx_id);
                }
            }
        }
        sess.take_events();
    }
    // Answer everything: catch up, send what is next, until nothing is pending.
    for _ in 0..200 {
        catch_up_some(&mut sess, &s, u64::MAX / 2, strict);
        if sess.pending().is_empty() {
            break;
        }
        send_head(&mut sess, &mut s);
    }
    assert_converged(&sess, &s);
}

fn pending_queued() -> fin_wasm::core::pending::State {
    fin_wasm::core::pending::State::Queued
}

proptest! {
    #![proptest_config(config(48))]

    #[test]
    fn converges(acts in prop::collection::vec(act(), 1..24)) {
        run(&acts, false);
    }

    #[test]
    fn predicts(acts in prop::collection::vec(act(), 1..24)) {
        run(&acts, true);
    }
}
